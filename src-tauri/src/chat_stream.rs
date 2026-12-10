const MAX_EVENT_BYTES: usize = 64 * 1024;

#[derive(Debug, serde::Deserialize, serde::Serialize)]
pub struct TokenUsage {
    prompt_tokens: u64,
    completion_tokens: u64,
}

#[derive(Debug, serde::Serialize)]
pub struct ChatReply {
    content: String,
    usage: Option<TokenUsage>,
}

impl ChatReply {
    pub(crate) fn content(&self) -> &str {
        &self.content
    }
}

#[derive(Default)]
struct ReplyStream {
    line: Vec<u8>,
    data: String,
    reply: String,
    reached_limit: bool,
    usage: Option<TokenUsage>,
}

impl ReplyStream {
    fn push(
        &mut self,
        chunk: &[u8],
        mut on_text: impl FnMut(&str) -> Result<(), String>,
    ) -> Result<bool, String> {
        for part in chunk.split_inclusive(|byte| *byte == b'\n') {
            if self.line.len() + part.len() > MAX_EVENT_BYTES {
                return Err("LM Studio sent a stream line that was too large.".to_owned());
            }

            self.line.extend_from_slice(part);
            if !part.ends_with(b"\n") {
                continue;
            }

            let line = std::str::from_utf8(&self.line)
                .map_err(|_| "LM Studio sent invalid UTF-8.".to_owned())?
                .trim_end_matches(['\r', '\n']);

            if line.is_empty() {
                let data = std::mem::take(&mut self.data);
                if self.dispatch(data.trim(), &mut on_text)? {
                    return Ok(true);
                }
            } else if let Some(data) = line.strip_prefix("data:") {
                let data = data.strip_prefix(' ').unwrap_or(data);
                if self.data.len() + data.len() + 1 > MAX_EVENT_BYTES {
                    return Err("LM Studio sent a stream event that was too large.".to_owned());
                }
                self.data.push_str(data);
                self.data.push('\n');
            }

            self.line.clear();
        }

        Ok(false)
    }

    fn dispatch(
        &mut self,
        data: &str,
        on_text: &mut impl FnMut(&str) -> Result<(), String>,
    ) -> Result<bool, String> {
        if data.is_empty() {
            return Ok(false);
        }
        if data == "[DONE]" {
            return Ok(true);
        }

        let event: serde_json::Value = serde_json::from_str(data)
            .map_err(|_| "LM Studio sent an unreadable stream event.".to_owned())?;
        if !event["error"].is_null() {
            return Err("LM Studio reported a chat error. Check its Developer tab.".to_owned());
        }

        if let (Some(prompt_tokens), Some(completion_tokens)) = (
            event["usage"]["prompt_tokens"].as_u64(),
            event["usage"]["completion_tokens"].as_u64(),
        ) {
            self.usage = Some(TokenUsage {
                prompt_tokens,
                completion_tokens,
            });
        }

        let choice = &event["choices"][0];
        self.reached_limit |= choice["finish_reason"].as_str() == Some("length");

        if let Some(text) = choice["delta"]["content"]
            .as_str()
            .filter(|text| !text.is_empty())
        {
            self.reply.push_str(text);
            on_text(text)?;
        }

        Ok(false)
    }

    fn finish(self) -> Result<ChatReply, String> {
        if self.reached_limit {
            return Err("The model hit its output limit.".to_owned());
        }
        if self.reply.trim().is_empty() {
            return Err("LM Studio returned an empty reply. Try a short text question.".to_owned());
        }

        Ok(ChatReply {
            content: self.reply,
            usage: self.usage,
        })
    }
}

pub async fn read_reply(
    mut response: reqwest::Response,
    mut on_text: impl FnMut(&str) -> Result<(), String>,
) -> Result<ChatReply, String> {
    let mut stream = ReplyStream::default();

    while let Some(chunk) = response.chunk().await.map_err(|error| {
        if error.is_timeout() {
            "LM Studio took too long to finish the reply.".to_owned()
        } else {
            "The connection to LM Studio was interrupted.".to_owned()
        }
    })? {
        if stream.push(&chunk, &mut on_text)? {
            return stream.finish();
        }
    }

    Err("LM Studio closed the connection before finishing the reply.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::ReplyStream;

    #[test]
    fn streams_visible_text_across_split_utf8_and_event_boundaries() {
        let wire = concat!(
            "data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"hidden\"}}]}\r\n\r\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":21,\"completion_tokens\":3}}\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Kumusta 🌏\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"!\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: [DONE]\n\n",
        );
        let mut stream = ReplyStream::default();
        let mut displayed = String::new();
        let mut done = false;

        for byte in wire.as_bytes().chunks(1) {
            if stream
                .push(byte, |text| {
                    displayed.push_str(text);
                    Ok(())
                })
                .unwrap()
            {
                done = true;
                break;
            }
        }

        assert!(done);
        assert_eq!(displayed, "Kumusta 🌏!");
        let reply = stream.finish().unwrap();
        assert_eq!(reply.content, displayed);
        let usage = reply.usage.unwrap();
        assert_eq!(usage.prompt_tokens, 21);
        assert_eq!(usage.completion_tokens, 3);
    }

    #[test]
    fn completes_a_reply_when_usage_is_unavailable() {
        let mut stream = ReplyStream::default();
        let wire = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hello\"}}],\"usage\":null}\n\n",
            "data: [DONE]\n\n",
        );

        assert!(stream.push(wire.as_bytes(), |_| Ok(())).unwrap());
        let reply = stream.finish().unwrap();
        assert_eq!(reply.content, "Hello");
        assert!(reply.usage.is_none());
    }

    #[test]
    fn marks_an_output_limited_reply_as_incomplete() {
        let mut stream = ReplyStream::default();
        let wire = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"Part\"},\"finish_reason\":\"length\"}]}\n\n",
            "data: [DONE]\n\n",
        );

        assert!(stream.push(wire.as_bytes(), |_| Ok(())).unwrap());
        assert_eq!(
            stream.finish().unwrap_err(),
            "The model hit its output limit."
        );
    }
}
