use std::collections::BTreeSet;
use std::time::Duration;

use reqwest::{Method, RequestBuilder, StatusCode};
use serde::Deserialize;

use crate::connection_settings::ConnectionSettings;

pub(crate) const TOKEN_ERROR: &str =
    "LM Studio requires a valid EVR_LM_STUDIO_TOKEN. Restart EVR after setting it.";

const MAX_MODELS_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

pub(crate) fn request(
    method: Method,
    port: u16,
    path: &'static str,
    timeout: Duration,
) -> Result<RequestBuilder, String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .connect_timeout(Duration::from_secs(5))
        .timeout(timeout)
        .build()
        .map_err(|_| "Could not prepare the LM Studio connection.".to_owned())?;

    let mut request = client.request(method, format!("http://127.0.0.1:{port}{path}"));
    if let Ok(token) = std::env::var("EVR_LM_STUDIO_TOKEN") {
        let token = token.trim();
        if !token.is_empty() {
            request = request.bearer_auth(token);
        }
    }

    Ok(request)
}

#[derive(Deserialize)]
struct ModelDirectory {
    models: Vec<ModelEntry>,
}

#[derive(Deserialize)]
struct ModelEntry {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    loaded_instances: Vec<LoadedInstance>,
}

#[derive(Deserialize)]
struct LoadedInstance {
    id: String,
}

fn loaded_chat_ids(body: &[u8], port: u16) -> Result<Vec<String>, serde_json::Error> {
    let directory: ModelDirectory = serde_json::from_slice(body)?;
    let ids: BTreeSet<_> = directory
        .models
        .into_iter()
        .filter(|model| model.kind == "llm")
        .flat_map(|model| model.loaded_instances)
        .filter_map(|instance| {
            if instance.id.as_str() != instance.id.trim() {
                return None;
            }

            ConnectionSettings {
                port,
                model: instance.id,
            }
            .validate()
            .ok()
            .map(|settings| settings.model)
        })
        .collect();

    Ok(ids.into_iter().collect())
}

#[tauri::command]
pub async fn detect_loaded_models(port: u16) -> Result<Vec<String>, String> {
    if port == 0 {
        return Err("Enter a port between 1 and 65535.".to_owned());
    }

    let mut response = request(Method::GET, port, "/api/v1/models", Duration::from_secs(8))?
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "LM Studio took too long to list loaded models.".to_owned()
            } else if error.is_connect() {
                format!(
                    "Could not connect to LM Studio on port {port}. Start the server and retry."
                )
            } else {
                "Could not request the loaded model list.".to_owned()
            }
        })?;

    let status = response.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(TOKEN_ERROR.to_owned());
    }
    if status == StatusCode::NOT_FOUND {
        return Err(
            "This server does not expose LM Studio’s loaded-model API. Enter the Model ID manually."
                .to_owned(),
        );
    }
    if !status.is_success() {
        return Err(format!(
            "LM Studio returned HTTP {status} while listing models."
        ));
    }

    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not finish reading the loaded model list.".to_owned())?
    {
        if chunk.len() > MAX_MODELS_RESPONSE_BYTES - body.len() {
            return Err(
                "The loaded model list is too large. Enter the Model ID manually.".to_owned(),
            );
        }
        body.extend_from_slice(&chunk);
    }

    loaded_chat_ids(&body, port).map_err(|_| {
        "LM Studio returned an unreadable model list. Enter the Model ID manually.".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_sorted_unique_ids_for_loaded_chat_instances() {
        let body = br#"{
            "models": [
                {"type":"llm","key":"downloaded-only","loaded_instances":[]},
                {"type":"llm","key":"model-on-disk","loaded_instances":[
                    {"id":"z-chat"}, {"id":"my-custom-chat-id"}
                ]},
                {"type":"embedding","loaded_instances":[{"id":"embedding-id"}]},
                {"type":"decision","loaded_instances":[{"id":"decision-id"}]},
                {"type":"llm","loaded_instances":[
                    {"id":"my-custom-chat-id"}, {"id":""}, {"id":" padded "}, {"id":"line\nbreak"}
                ]}
            ]
        }"#;

        let ids = loaded_chat_ids(body, 5985).unwrap();
        assert_eq!(ids, ["my-custom-chat-id", "z-chat"]);
    }

    #[test]
    fn distinguishes_an_empty_catalog_from_an_invalid_response() {
        assert!(
            loaded_chat_ids(br#"{"models":[]}"#, 5985)
                .unwrap()
                .is_empty()
        );
        assert!(loaded_chat_ids(br#"{"data":[]}"#, 5985).is_err());
    }
}
