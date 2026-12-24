//! The wasm half of the extension pair (`tests/extension_pair.rs`, horizon-rust/horizon#27537):
//! it answers its own `#[mod_api::extension]` trait `Heat` for `test:heat_box` block entities, and
//! asks the native half's `ChemicalHandler`, of which it writes its own copy, for `test:chem_box`.
use mod_api::{
    BlockSide, CapabilityKey, Flow, Hooks, Registrar, RegistrationContext, ServerChatEvent,
    ServerHost, Text,
};
use std::sync::Mutex;

/// The native library's Wire type, as this add-on writes it.
#[derive(Clone, Debug, Default, PartialEq, mod_api::Wire)]
pub struct ChemicalStack {
    pub chemical: String,
    pub amount: u64,
}

/// The native library's handler trait: this add-on's own copy, never linked to the library's code.
#[mod_api::extension]
pub trait ChemicalHandler: Send + Sync {
    fn tanks(&self, host: &mut dyn ServerHost) -> usize;
    fn contents(&self, host: &mut dyn ServerHost, tank: usize) -> Option<ChemicalStack>;
    fn insert(&self, host: &mut dyn ServerHost, stack: &ChemicalStack) -> u64;
}
pub const CHEMICAL: CapabilityKey<dyn ChemicalHandler> = CapabilityKey::extension("test:chemical");

/// This mod's own handler trait, which the native half asks.
#[mod_api::extension]
pub trait Heat: Send + Sync {
    fn temperature(&self, host: &mut dyn ServerHost) -> f64;
    fn add(&self, host: &mut dyn ServerHost, joules: f64, by: Option<&str>) -> f64;
    fn reset(&self, host: &mut dyn ServerHost, fail: bool);
}
pub const HEAT: CapabilityKey<dyn Heat> = CapabilityKey::extension("test:heat");

/// Where the test world's two block entities are.
const CHEM_BOX: [i32; 3] = [0, 64, 0];
const HEAT_BOX: [i32; 3] = [1, 64, 0];

/// The heat box's temperature: it lives in this mod's memory only.
static TEMPERATURE: Mutex<f64> = Mutex::new(300.0);

struct HeatBox;
impl Heat for HeatBox {
    fn reset(&self, _: &mut dyn ServerHost, fail: bool) {
        assert!(!fail, "the heat provider stopped");
        *TEMPERATURE.lock().unwrap() = 300.0;
    }

    fn temperature(&self, _: &mut dyn ServerHost) -> f64 {
        *TEMPERATURE.lock().unwrap()
    }
    /// A caller that names itself heats the box twice as fast, so its answer shows that the
    /// `Option<&str>` crossed.
    fn add(&self, _: &mut dyn ServerHost, joules: f64, by: Option<&str>) -> f64 {
        let rate = if by.is_some() { 0.2 } else { 0.1 };
        let mut temperature = TEMPERATURE.lock().unwrap();
        *temperature += joules * rate;
        *temperature
    }
}

#[derive(Default)]
pub struct Mod;

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _cx: &RegistrationContext) {
        let kind = registrar.block_entity_type_key("test:heat_box");
        registrar.block_entity_capability(&HEAT, &kind, |_, at: BlockSide| {
            (at.pos == HEAT_BOX).then(|| Box::new(HeatBox) as Box<dyn Heat>)
        });
    }

    /// `chemical`: fill the native half's tank and report what it answered; `temperature`: this
    /// mod's own heat box, as the native half left it.
    fn server_chat(&self, host: &mut dyn ServerHost, event: &mut ServerChatEvent<'_>) -> Flow {
        let answer = match event.raw_text {
            "chemical" => {
                let handler = host
                    .level("minecraft:overworld")
                    .and_then(|level| level.capability(host, &CHEMICAL, CHEM_BOX, None));
                match handler {
                    None => "none".to_owned(),
                    Some(handler) => {
                        let tanks = handler.tanks(host);
                        let hydrogen = ChemicalStack {
                            chemical: "test:hydrogen".into(),
                            amount: 600,
                        };
                        let first = handler.insert(host, &hydrogen);
                        let second = handler.insert(host, &hydrogen);
                        let held = handler.contents(host, 0).map_or("none".to_owned(), |s| {
                            format!("{} {}", s.chemical, s.amount)
                        });
                        format!("tanks={tanks} inserted={first},{second} contents={held}")
                    }
                }
            }
            "temperature" => format!("temperature={}", *TEMPERATURE.lock().unwrap()),
            _ => return Flow::Continue,
        };
        *event.message = Text::literal(format!("extension_wasm: {answer}"));
        Flow::Continue
    }
}
