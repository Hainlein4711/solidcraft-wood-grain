//! Wood Grain Wrap for SolidCraft: wood grain on round faces, as real surfaces.
//!
//! - `wrap-face`: cuts a grain into the outside of a cylinder or cone of a body, round what
//!   stands on it.
//! - `grain-vase`: a hollow vase with a grain round it.

#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod attached;
mod common;
mod face;
mod grain;
mod host;
mod tools;

#[cfg(target_arch = "wasm32")]
mod component {
    wit_bindgen::generate!({ path: "wit", world: "command-dialog-plugin" });

    use craft::plugin::{commands, control};
    use craft::plugin::types::{FieldFailure, PluginError};
    use exports::craft::plugin::dialog_provider;
    use exports::craft::plugin::entry::Guest;
    use serde_json::{Value, json};

    use crate::common::PlanError;
    use crate::{host, tools};

    struct Plugin;

    impl Guest for Plugin {
        fn execute(entry: String, params: String) -> Result<String, PluginError> {
            let params = parse(&params)?;
            let reply = tools::run(&mut App, &entry, &params).map_err(|e| name_field(&entry, e))?;
            Ok(reply.to_string())
        }
    }

    impl dialog_provider::Guest for Plugin {
        fn update_fields(_entry: String, values: String) -> Result<String, PluginError> {
            Ok(tools::dialog_patches(&parse(&values)?).to_string())
        }
    }

    /// SolidCraft, with a free name for every new named body.
    struct App;

    impl tools::Host for App {
        type Error = PluginError;

        fn run(&mut self, command: &str, mut params: Value) -> Result<Value, PluginError> {
            if let Some(wanted) = params.get("body_name").and_then(Value::as_str) {
                let measured = commands::run("inspect.measure", "{}")?;
                params["body_name"] = json!(host::free_name(wanted, &measured));
            }
            parse(&commands::run(command, &params.to_string())?)
        }

        fn preview(&mut self) -> bool {
            commands::run("plugin.preview", "{}")
                .ok()
                .and_then(|reply| parse(&reply).ok())
                .is_some_and(|reply| reply["preview"] == true)
        }

        fn progress(&mut self, fraction: f32, message: &str) {
            control::progress(fraction, message);
        }

        fn cancelled(&mut self) -> bool {
            control::cancelled()
        }
    }

    impl From<PlanError> for PluginError {
        fn from(e: PlanError) -> Self {
            invalid(e.field, e.reason)
        }
    }

    fn parse(text: &str) -> Result<Value, PluginError> {
        serde_json::from_str(text).map_err(|e| invalid("reply", e.to_string()))
    }

    /// The error with its field's dialog title in the text.
    fn name_field(entry: &str, error: PluginError) -> PluginError {
        match error {
            PluginError::InvalidInput(FieldFailure { field, reason }) => {
                let reason = host::explain(entry, &field, &reason);
                PluginError::InvalidInput(FieldFailure { field, reason })
            }
            other => other,
        }
    }

    fn invalid(field: &str, reason: impl Into<String>) -> PluginError {
        PluginError::InvalidInput(FieldFailure {
            field: field.into(),
            reason: reason.into(),
        })
    }

    export!(Plugin);
}
