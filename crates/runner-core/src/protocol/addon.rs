//! Generic add-on extension points (CR-005, `feature-plan.md` §0.3).
//!
//! Pure plumbing for a private paid module. No paid logic lives here:
//! a mission lifecycle hook, panel slots, an add-on protocol namespace,
//! and a per-session usage event stream. Written generically so the hooks
//! could be proposed upstream.

use serde::{Deserialize, Serialize};
use std::sync::Mutex;

/// Protocol namespace reserved for add-on requests.
pub const ADDON_NAMESPACE: &str = "addon";

/// Frontend-observable channel for mission lifecycle events. The daemon's
/// `EventChannel` can forward [`MissionLifecycleEvent`] under this name;
/// the type itself stays UI-agnostic.
pub const LIFECYCLE_CHANNEL: &str = "mission/lifecycle";

/// Frontend-observable channel for per-session usage events.
pub const USAGE_EVENT_CHANNEL: &str = "session/usage";

/// Mission lifecycle transitions an add-on can observe. Deliberately small:
/// settled, needs-review, and approved. Paid features (evidence pack,
/// second approval) build on top without changing this enum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MissionLifecycleEvent {
    Settled { mission_id: String },
    NeedsReview { mission_id: String },
    Approved { mission_id: String },
}

impl MissionLifecycleEvent {
    pub fn mission_id(&self) -> &str {
        match self {
            Self::Settled { mission_id }
            | Self::NeedsReview { mission_id }
            | Self::Approved { mission_id } => mission_id,
        }
    }

    pub fn channel() -> &'static str {
        LIFECYCLE_CHANNEL
    }

    pub fn valid(&self) -> bool {
        !self.mission_id().is_empty()
    }
}

/// Slots an add-on panel can occupy. The paid module renders into these;
/// the public app owns the layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelSlot {
    MissionWorkspace,
    Settings,
}

/// One add-on panel registration. `id` is namespaced by the add-on
/// (e.g. `evidence-pack`); the host decides placement within the slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelDefinition {
    pub id: String,
    pub title: String,
    pub slot: PanelSlot,
}

impl PanelDefinition {
    pub fn valid(&self) -> bool {
        !self.id.is_empty() && !self.title.is_empty()
    }
}

/// A namespaced add-on request. The host routes by `namespace`; only
/// [`ADDON_NAMESPACE`] reaches registered add-ons. Payload stays opaque
/// JSON so new methods need no protocol change.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddonRequest {
    pub namespace: String,
    pub method: String,
    #[serde(default)]
    pub params: serde_json::Value,
}

impl AddonRequest {
    pub fn valid(&self) -> bool {
        self.namespace == ADDON_NAMESPACE && !self.method.is_empty()
    }
}

/// What a per-session usage sample measures. Generic counters only —
/// no vendor pricing or entitlement logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionUsageEventKind {
    CommandOutput,
    ToolOutput,
}

/// One per-session usage sample, emitted as sessions produce output.
/// Aggregators (spend control, efficiency) subscribe; this type only
/// carries the facts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionUsageEvent {
    pub session_id: String,
    pub kind: SessionUsageEventKind,
    pub units: u64,
}

impl SessionUsageEvent {
    pub fn valid(&self) -> bool {
        !self.session_id.is_empty()
    }

    pub fn channel() -> &'static str {
        USAGE_EVENT_CHANNEL
    }
}

/// In-process registry a stub (or the private module) uses in tests and
/// in the host: panels are stored, lifecycle events fan out over a
/// broadcast channel so every subscriber observes the same owned value.
pub struct AddonRegistry {
    panels: Mutex<Vec<PanelDefinition>>,
    tx: tokio::sync::broadcast::Sender<MissionLifecycleEvent>,
}

impl AddonRegistry {
    pub fn new() -> Self {
        let (tx, _) = tokio::sync::broadcast::channel(64);
        Self {
            panels: Mutex::new(Vec::new()),
            tx,
        }
    }

    /// Register a panel. Duplicate ids replace the previous entry so a
    /// reloaded add-on cannot double-mount.
    pub fn register_panel(&self, panel: PanelDefinition) {
        let mut panels = self.panels.lock().expect("addon panels lock");
        if let Some(slot) = panels.iter_mut().find(|p| p.id == panel.id) {
            *slot = panel;
        } else {
            panels.push(panel);
        }
    }

    pub fn panels(&self) -> Vec<PanelDefinition> {
        self.panels.lock().expect("addon panels lock").clone()
    }

    pub fn panels_for(&self, slot: PanelSlot) -> Vec<PanelDefinition> {
        self.panels
            .lock()
            .expect("addon panels lock")
            .iter()
            .filter(|p| p.slot == slot)
            .cloned()
            .collect()
    }

    pub fn subscribe(&self) -> tokio::sync::broadcast::Receiver<MissionLifecycleEvent> {
        self.tx.subscribe()
    }

    /// Emit one lifecycle event. With no live subscriber the event is
    /// dropped; producers never block. Invalid (empty mission id) events
    /// are ignored so a typo cannot poison subscribers.
    pub fn emit_lifecycle(&self, event: MissionLifecycleEvent) {
        if event.valid() {
            let _ = self.tx.send(event);
        }
    }
}

impl Default for AddonRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stub_addon_registers_panel_and_receives_lifecycle_events() {
        let registry = AddonRegistry::new();
        registry.register_panel(PanelDefinition {
            id: "stub-evidence".into(),
            title: "Stub evidence".into(),
            slot: PanelSlot::MissionWorkspace,
        });
        registry.register_panel(PanelDefinition {
            id: "stub-plan".into(),
            title: "Stub plan".into(),
            slot: PanelSlot::Settings,
        });

        assert_eq!(registry.panels().len(), 2);
        assert_eq!(registry.panels_for(PanelSlot::MissionWorkspace).len(), 1);
        assert_eq!(registry.panels_for(PanelSlot::Settings).len(), 1);

        let mut rx = registry.subscribe();
        registry.emit_lifecycle(MissionLifecycleEvent::Settled {
            mission_id: "m1".into(),
        });
        registry.emit_lifecycle(MissionLifecycleEvent::NeedsReview {
            mission_id: "m1".into(),
        });
        registry.emit_lifecycle(MissionLifecycleEvent::Approved {
            mission_id: "m1".into(),
        });

        let kinds: Vec<String> = (0..3)
            .map(|_| {
                rx.try_recv()
                    .expect("lifecycle event")
                    .mission_id()
                    .to_owned()
            })
            .collect();
        assert_eq!(kinds, vec!["m1", "m1", "m1"]);

        // Empty mission ids never reach subscribers.
        registry.emit_lifecycle(MissionLifecycleEvent::Settled {
            mission_id: String::new(),
        });
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn addon_requests_are_namespaced_and_usage_events_are_per_session() {
        let ok = AddonRequest {
            namespace: ADDON_NAMESPACE.into(),
            method: "evidence.get".into(),
            params: serde_json::json!({ "mission_id": "m1" }),
        };
        assert!(ok.valid());

        let wrong_namespace = AddonRequest {
            namespace: "core".into(),
            ..ok.clone()
        };
        assert!(!wrong_namespace.valid());

        let usage = SessionUsageEvent {
            session_id: "s1".into(),
            kind: SessionUsageEventKind::CommandOutput,
            units: 1024,
        };
        assert!(usage.valid());
        assert_eq!(SessionUsageEvent::channel(), USAGE_EVENT_CHANNEL);
        assert_eq!(MissionLifecycleEvent::channel(), LIFECYCLE_CHANNEL);
    }
}
