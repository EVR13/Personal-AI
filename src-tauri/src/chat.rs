use std::time::Duration;

const LM_STUDIO_URL: &str = "http://127.0.0.1:5985/v1/chat/completions";
const MODEL: &str = "prism-ml/bonsai-27b";
const MAX_MESSAGE_LENGTH: usize = 2_000;

#[tauri::command]
pub async fn send_chat(message: String) -> Result<String, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Enter a message first.".to_owned());
    }
    if message.encode_utf16().count() > MAX_MESSAGE_LENGTH {
        return Err("Keep your message under 2,000 characters.".to_owned());
    }

    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| "Could not prepare the LM Studio connection.".to_owned())?;

    let mut request = client.post(LM_STUDIO_URL).json(&serde_json::json!({
        "model": MODEL,
        "messages": [{ "role": "user", "content": message }],
        "stream": false,
        "max_tokens": 2048
    }));

    if let Ok(token) = std::env::var("EVR_LM_STUDIO_TOKEN") {
        let token = token.trim();
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
    }

    let response = request.send().await.map_err(|error| {
        if error.is_timeout() {
            "LM Studio took too long to reply. Try a shorter message.".to_owned()
        } else if error.is_connect() {
            "Could not connect to LM Studio on port 5985. Start the server and retry.".to_owned()
        } else {
            "Could not send the message to LM Studio.".to_owned()
        }
    })?;

    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(
            "LM Studio requires a valid EVR_LM_STUDIO_TOKEN. Restart EVR after setting it."
                .to_owned(),
        );
    }
    if !status.is_success() {
        return Err(format!(
            "LM Studio returned HTTP {status}. Check that {MODEL} is loaded."
        ));
    }

    let completion: serde_json::Value = response.json().await.map_err(|error| {
        if error.is_timeout() {
            "LM Studio took too long to finish the reply.".to_owned()
        } else {
            "LM Studio returned a reply EVR could not read.".to_owned()
        }
    })?;
    let choice = &completion["choices"][0];

    if choice["finish_reason"].as_str() == Some("length") {
        return Err("The model hit its output limit. Try a shorter request.".to_owned());
    }

    choice["message"]["content"]
        .as_str()
        .map(str::trim)
        .filter(|reply| !reply.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "LM Studio returned an empty reply. Try a short text question.".to_owned())
}
