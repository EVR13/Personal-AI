use std::time::Duration;

use crate::chat_control::ActiveChat;

use crate::chat_stream::ChatReply;

use crate::connection_settings::load_connection_settings;

const MAX_MESSAGE_LENGTH: usize = 2_000;

#[derive(serde::Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ChatEvent {
    Started { id: u32 },
    Text { text: String },
}

#[tauri::command]
pub async fn send_chat(
    app: tauri::AppHandle,
    message: String,
    on_event: tauri::ipc::Channel<ChatEvent>,
    active_chat: tauri::State<'_, ActiveChat>,
) -> Result<Option<ChatReply>, String> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Enter a message first.".to_owned());
    }
    if message.encode_utf16().count() > MAX_MESSAGE_LENGTH {
        return Err("Keep your message under 2,000 characters.".to_owned());
    }

    let (running, cancelled) = active_chat.begin()?;
    on_event
        .send(ChatEvent::Started { id: running.id })
        .map_err(|_| "EVR could not start displaying the reply.".to_owned())?;

    tokio::select! {
        biased;
        result = cancelled => result
            .map(|()| None)
            .map_err(|_| "EVR lost track of the active reply.".to_owned()),
        result = stream_chat(app, message, &on_event) => result.map(Some),
    }
}

#[tauri::command]
pub fn stop_chat(
    request_id: u32,
    active_chat: tauri::State<'_, ActiveChat>,
) -> Result<bool, String> {
    active_chat.stop(request_id)
}

async fn stream_chat(
    app: tauri::AppHandle,
    message: &str,
    on_event: &tauri::ipc::Channel<ChatEvent>,
) -> Result<ChatReply, String> {
    let settings = load_connection_settings(app).await?;
    let port = settings.port;
    let model = settings.model;
    let url = format!("http://127.0.0.1:{port}/v1/chat/completions");

    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(120))
        .build()
        .map_err(|_| "Could not prepare the LM Studio connection.".to_owned())?;

    let mut request = client.post(url).json(&serde_json::json!({
        "model": &model,
        "messages": [{ "role": "user", "content": message }],
        "stream": true,
        "stream_options": { "include_usage": true },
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
            format!("Could not connect to LM Studio on port {port}. Check the server and retry.")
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
            "LM Studio returned HTTP {status}. Check that {model} is loaded."
        ));
    }

    crate::chat_stream::read_reply(response, |text| {
        on_event
            .send(ChatEvent::Text {
                text: text.to_owned(),
            })
            .map_err(|_| "EVR could not display the next part of the reply.".to_owned())
    })
    .await
}
