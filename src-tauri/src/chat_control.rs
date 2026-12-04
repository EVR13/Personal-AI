use std::sync::Mutex;
use tokio::sync::oneshot;

const STATE_ERROR: &str = "EVR could not read the active chat state.";

#[derive(Default)]
pub struct ActiveChat {
    state: Mutex<ChatState>,
}

#[derive(Default)]
struct ChatState {
    last_id: u32,
    reply: Option<ActiveReply>,
}

struct ActiveReply {
    id: u32,
    cancel: Option<oneshot::Sender<()>>,
}

pub struct RunningReply<'a> {
    pub id: u32,
    chat: &'a ActiveChat,
}

impl Drop for RunningReply<'_> {
    fn drop(&mut self) {
        if let Ok(mut state) = self.chat.state.lock() {
            state.reply = None;
        }
    }
}

impl ActiveChat {
    pub fn begin(&self) -> Result<(RunningReply<'_>, oneshot::Receiver<()>), String> {
        let mut state = self.state.lock().map_err(|_| STATE_ERROR.to_owned())?;
        if state.reply.is_some() {
            return Err("An EVR reply is already in progress.".to_owned());
        }

        state.last_id = state.last_id.wrapping_add(1);
        let id = state.last_id;
        let (cancel, cancelled) = oneshot::channel();
        state.reply = Some(ActiveReply {
            id,
            cancel: Some(cancel),
        });

        Ok((RunningReply { id, chat: self }, cancelled))
    }

    pub fn stop(&self, id: u32) -> Result<bool, String> {
        let mut state = self.state.lock().map_err(|_| STATE_ERROR.to_owned())?;
        let Some(reply) = state.reply.as_mut().filter(|reply| reply.id == id) else {
            return Ok(false);
        };

        Ok(reply
            .cancel
            .take()
            .is_some_and(|cancel| cancel.send(()).is_ok()))
    }
}

#[cfg(test)]
mod tests {
    use super::ActiveChat;
    use tokio::sync::oneshot::error::TryRecvError;

    #[test]
    fn stop_signals_the_matching_reply_once_and_keeps_its_slot_until_it_finishes() {
        let chat = ActiveChat::default();
        let (reply, mut cancelled) = chat.begin().unwrap();

        assert!(!chat.stop(reply.id.wrapping_add(1)).unwrap());
        assert!(matches!(cancelled.try_recv(), Err(TryRecvError::Empty)));

        assert!(chat.stop(reply.id).unwrap());
        assert!(cancelled.try_recv().is_ok());
        assert!(!chat.stop(reply.id).unwrap());
        assert!(chat.begin().is_err());
    }

    #[test]
    fn a_late_stop_cannot_cancel_the_next_reply() {
        let chat = ActiveChat::default();
        let (previous, _previous_cancelled) = chat.begin().unwrap();
        let previous_id = previous.id;
        drop(previous);

        let (current, mut cancelled) = chat.begin().unwrap();
        assert_ne!(current.id, previous_id);
        assert!(!chat.stop(previous_id).unwrap());
        assert!(matches!(cancelled.try_recv(), Err(TryRecvError::Empty)));
    }
}
