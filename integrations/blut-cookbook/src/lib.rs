//! **blut-cookbook-liminal**: BLUT stages for the work Liminal asks for.
//!
//! Liminal reads documents and does not run programs. When a document calls
//! for work, `lim effects plan` writes a BLUT plan with one node per request.
//! This cookbook supplies the stages those nodes name, and
//! [`receipts::run_plan`] runs the plan and writes the receipts file that
//! `lim compile --receipts` records in Liminal's graph.
//!
//! The two sides share only those two JSON files.

pub mod receipts;
pub mod uci;

use blut::framework::stage::ErasedStageCtor;
use blut::framework::{Cookbook, Registry, Stage};
use blut::recipes::recipe::RecipeDef;

/// The Liminal cookbook. It has no recipes: its stages are reached only
/// through plan files.
pub struct LiminalCookbook;

impl Cookbook for LiminalCookbook {
    fn name(&self) -> &'static str {
        "liminal"
    }

    fn recipes(&self) -> &'static [&'static RecipeDef] {
        &[]
    }

    fn stages_erased(&self) -> &'static [(&'static str, ErasedStageCtor)] {
        static STAGES: &[(&str, ErasedStageCtor)] =
            &[(uci::UciEval::NAME, || std::sync::Arc::new(uci::UciEval))];
        STAGES
    }
}

/// A [`Registry`] holding exactly the Liminal cookbook.
#[must_use]
pub fn registry() -> Registry {
    let mut registry = Registry::new();
    registry.register(Box::new(LiminalCookbook));
    registry
}
