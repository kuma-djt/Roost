use pidgin_core::Registry;
use roost::read::{Event, recording};

pub fn registry() -> Registry {
    Registry::from_json(include_bytes!("../../examples/registry.fictional.json")).unwrap()
}

pub fn read(text: &str) -> Vec<Event> {
    recording(text, &registry())
}
