use crate::{session::Rpc, Location};
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::Result;

pub struct Notifications {
    rpc: Rpc,
    cursor: u64,
}

#[derive(Deserialize)]
struct Event {
    body: Value,
}

impl Notifications {
    pub fn open(loc: &Location) -> Result<Self> {
        let mut rpc = Rpc::connect(loc)?;
        let mut reply = rpc.call("events.subscribe", json!({"filter":"notifications"}))?;
        let cursor = serde_json::from_value(reply["cursor"].take())?;
        Ok(Self { rpc, cursor })
    }

    pub fn poll(&mut self) -> Result<Vec<Value>> {
        let mut reply = self.rpc.call(
            "events.subscribe",
            json!({"filter":"notifications","since":self.cursor}),
        )?;
        let cursor = serde_json::from_value(reply["cursor"].take())?;
        if cursor < self.cursor {
            self.cursor = cursor;
            return Ok(Vec::new());
        }
        let events: Vec<Event> = serde_json::from_value(reply["events"].take())?;
        self.cursor = cursor;
        Ok(events.into_iter().map(|event| event.body).collect())
    }
}
