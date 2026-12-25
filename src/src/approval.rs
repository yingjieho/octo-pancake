//! The question a person answers before an agent sends traffic to a new host. One at a time.
use crate::engine::plan::Load;
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Refused,
    Once,
    Always,
    #[serde(skip)]
    Expired,
    #[serde(skip)]
    Withdrawn,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: String,
    pub agent: String,
    /// "run" or "debug".
    pub kind: &'static str,
    pub plan: String,
    /// Every host other than this machine.
    pub hosts: Vec<String>,
    /// The ones that are always allowed already.
    pub known: Vec<String>,
    pub load: Load,
    pub scenarios: usize,
    pub requests: usize,
    pub seconds_left: u64,
}

struct Pending {
    question: Question,
    until: Instant,
    reply: oneshot::Sender<Answer>,
}

struct State {
    pending: Option<Pending>,
    /// No new question before this time.
    quiet_until: Instant,
}

pub struct Approvals {
    state: Mutex<State>,
    pause: Duration,
}

impl Approvals {
    /// `pause` gives the person a break after a "no", and stops agents from swapping questions under their pointer.
    pub fn new(pause: Duration) -> Self {
        Approvals { state: Mutex::new(State { pending: None, quiet_until: Instant::now() }), pause }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn open(&self, question: Question, within: Duration) -> Result<oneshot::Receiver<Answer>, String> {
        let mut state = self.state();
        if state.pending.is_some() {
            return Err("Another request is already waiting for the person's approval. Wait for that answer first.".into());
        }
        if Instant::now() < state.quiet_until {
            return Err("The last request was refused or taken back a moment ago. Wait a few seconds, and only ask again if the person wants it.".into());
        }
        let (reply, answer) = oneshot::channel();
        state.pending = Some(Pending { question, until: Instant::now() + within, reply });
        Ok(answer)
    }

    /// The first answer counts. False when this question is no longer open.
    pub fn answer(&self, id: &str, answer: Answer) -> bool {
        let mut state = self.state();
        let Some(taken) = state.pending.take_if(|p| p.question.id == id) else { return false };
        if matches!(answer, Answer::Refused | Answer::Withdrawn) {
            state.quiet_until = Instant::now() + self.pause;
        }
        taken.reply.send(answer).is_ok()
    }

    /// Waits for the answer. Silence means no.
    pub async fn wait(&self, id: &str, mut answer: oneshot::Receiver<Answer>, within: Duration) -> Answer {
        if let Ok(given) = tokio::time::timeout(within, &mut answer).await {
            return given.unwrap_or(Answer::Withdrawn);
        }
        self.answer(id, Answer::Expired);
        answer.await.unwrap_or(Answer::Withdrawn) // an answer given at the last moment still counts
    }

    pub fn current(&self) -> Option<Question> {
        self.state().pending.as_ref().map(|p| Question {
            seconds_left: p.until.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64,
            ..p.question.clone()
        })
    }
}
