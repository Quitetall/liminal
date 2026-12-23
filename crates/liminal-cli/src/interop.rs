//! The parts `lim make` reads, as the check of the functions they share
//! sees them (see [`liminal_workspace::interop`]).

use liminal_dialect::Problem;
use liminal_ir::checked::Linkage;
use liminal_ir::{Checked, SymbolKind};
pub(crate) use liminal_workspace::interop::Place;
use liminal_workspace::interop::{Part, Shared};

/// A part of a program read into checked IR, and where its places are.
pub(crate) struct Unit<'a> {
    pub(crate) checked: &'a Checked,
    pub(crate) place: &'a dyn Fn(usize) -> Place,
}

/// The problems of `units`, the parts of one program, with the functions
/// they share.
pub(crate) fn check(units: &[Unit<'_>]) -> Vec<Problem> {
    let parts: Vec<Part<'_>> = units
        .iter()
        .map(|unit| {
            // Where the name is written, as the editor says it; else where
            // the item starts.
            let at = |name: &str, kind: SymbolKind, start: usize| {
                let symbol = unit
                    .checked
                    .symbols
                    .iter()
                    .find(|s| s.kind == kind && s.name == name && !s.builtin);
                (unit.place)(symbol.map_or(start, |s| s.span.start))
            };
            let functions = |linkage: Linkage, kind: SymbolKind| -> Vec<Shared<'_>> {
                unit.checked
                    .module
                    .functions
                    .iter()
                    .filter(|f| f.linkage == linkage)
                    .map(|f| Shared {
                        name: &f.name,
                        sig: &f.sig,
                        place: at(&f.name, kind, f.span.start),
                    })
                    .collect()
            };
            Part {
                defines: functions(Linkage::Export, SymbolKind::Function),
                describes: unit
                    .checked
                    .provides
                    .iter()
                    .map(|p| Shared {
                        name: &p.name,
                        sig: &p.sig,
                        place: at(&p.name, SymbolKind::Provide, p.span.start),
                    })
                    .collect(),
                imports: functions(Linkage::Import, SymbolKind::Import),
            }
        })
        .collect();
    liminal_workspace::interop::check(&parts)
}
