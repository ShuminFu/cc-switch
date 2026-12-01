//! Capability-aware routing (CCS-713).
//!
//! A candidate whose outbound model is known to lack something the request
//! needs — image input, tool use, a context window large enough for the
//! estimated request — is skipped. Unknown capabilities never skip (fail
//! open), and when every candidate would be skipped they are all kept: the
//! upstream decides, as before.

use crate::model_capabilities::{
    capabilities_for_provider, registry_capabilities_for, ModelCapabilities,
};
use crate::provider::Provider;

/// What a request needs from a model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Requirements {
    pub images: bool,
    pub tools: bool,
    /// Estimated request size in tokens.
    pub context_tokens: u64,
}

impl Requirements {
    pub fn is_trivial(&self) -> bool {
        !self.images && !self.tools && self.context_tokens == 0
    }
}

/// Why `caps` cannot serve a request with `needs` on `model`, if it cannot.
pub fn missing(caps: &ModelCapabilities, needs: &Requirements, model: &str) -> Option<String> {
    if needs.images && caps.image_input == Some(false) {
        return Some(format!("model {model} has no image input"));
    }
    if needs.tools && caps.tools == Some(false) {
        return Some(format!("model {model} does not support tools"));
    }
    // A `[1m]` marker asks for the extended context of the same model id:
    // the table's window does not apply.
    if !crate::model_id::has_context_marker(model) {
        if let Some(window) = caps.context_window {
            if needs.context_tokens > window {
                return Some(format!(
                    "request ~{} tokens exceeds the {window}-token context of {model}",
                    needs.context_tokens
                ));
            }
        }
    }
    None
}

/// The model `provider` would be sent for `client_model` (provider model
/// mapping, or the rule's outbound model when one is forced).
pub fn outbound_model(provider: &Provider, client_model: &str, forced: Option<&str>) -> String {
    match forced {
        Some(model) => model.to_string(),
        None => crate::proxy::model_mapper::ModelMapping::from_provider(provider)
            .map_model(client_model),
    }
}

/// Whether provider `settings` declare model capabilities of their own
/// (`modelCatalog`, `models`). Precomputed per provider in the routing
/// snapshot (CCS-1107), so providers without a declaration skip the scan.
pub fn declares_capabilities(settings: &serde_json::Value) -> bool {
    settings.get("modelCatalog").is_some() || settings.get("models").is_some()
}

/// Why `provider` cannot serve the request, if it cannot; `declares` is the
/// provider's precomputed [`declares_capabilities`].
pub fn check_with(
    provider: &Provider,
    client_model: &str,
    forced: Option<&str>,
    needs: &Requirements,
    declares: bool,
) -> Option<String> {
    if needs.is_trivial() {
        return None;
    }
    let model = outbound_model(provider, client_model, forced);
    if model.trim().is_empty() {
        return None;
    }
    // CCS-1316: what this provider's own model list reported comes before
    // the model-only sources.
    let caps = if declares {
        capabilities_for_provider(&provider.id, &provider.settings_config, &model)
    } else {
        registry_capabilities_for(Some(&provider.id), &model)
    };
    missing(&caps, needs, &model)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caps(image: Option<bool>, window: Option<u64>, tools: Option<bool>) -> ModelCapabilities {
        ModelCapabilities {
            image_input: image,
            context_window: window,
            tools,
            ..Default::default()
        }
    }

    #[test]
    fn unknown_capabilities_never_skip() {
        let needs = Requirements {
            images: true,
            tools: true,
            context_tokens: 10_000_000,
        };
        assert_eq!(missing(&ModelCapabilities::default(), &needs, "m"), None);
    }

    #[test]
    fn each_missing_capability_is_named() {
        let images = Requirements {
            images: true,
            ..Default::default()
        };
        assert!(missing(&caps(Some(false), None, None), &images, "m")
            .unwrap()
            .contains("image"));
        assert_eq!(missing(&caps(Some(true), None, None), &images, "m"), None);

        let tools = Requirements {
            tools: true,
            ..Default::default()
        };
        assert!(missing(&caps(None, None, Some(false)), &tools, "m")
            .unwrap()
            .contains("tools"));

        let long = Requirements {
            context_tokens: 9_000,
            ..Default::default()
        };
        assert!(missing(&caps(None, Some(8_000), None), &long, "m")
            .unwrap()
            .contains("8000-token context"));
        assert_eq!(missing(&caps(None, Some(10_000), None), &long, "m"), None);
        assert_eq!(
            missing(&caps(None, Some(8_000), None), &long, "m[1m]"),
            None,
            "the [1m] marker requests the extended context"
        );
    }
}
