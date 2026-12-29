//! How the log names things: as the answers of the tools do.

use serde::Serialize;
use serde_json::Value;

/// The name a value has in the answers of the tools, such as `container_app` for a kind.
pub fn name(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        // nothing but enums of names is asked for
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::name;
    use crate::{
        state::CallerKind,
        stops::{Kind, Outcome, Phase, Refusal},
    };

    #[test]
    fn the_log_says_what_the_answers_say() {
        assert_eq!(name(&CallerKind::Person), "person");
        assert_eq!(name(&Kind::ContainerApp), "container_app");
        assert_eq!(name(&Outcome::NotRunning), "not_running");
        assert_eq!(name(&Phase::Stopping), "stopping");
        assert_eq!(name(&Refusal::OwnSubscription), "own_subscription");
    }
}
