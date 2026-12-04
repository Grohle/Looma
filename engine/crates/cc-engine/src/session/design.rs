//! Designing in the fitting room and on the table: drawing on the hanging garment and on the mannequin,
//! laying areas of the body flat as pieces, folding and laying pieces by hand before they are draped,
//! shapes drafted on the table, and blocks drafted from measurements.

mod draft;
mod drafter;
mod fold;
mod garment;
mod hang;
mod skin;
#[cfg(test)]
mod tests;

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::Document;
use cc_core::json::Json;
use cc_core::math::Vec3;

pub use drafter::BLOCKS;
pub use fold::{HOW as LAID, SIDES as FOLD_SIDES};
pub use garment::BECOMES;
pub use skin::DETAIL;

/// What designing keeps between commands; none of it is part of the garment.
#[derive(Default)]
pub(super) struct Working {
    /// How the garment hung before an edit that cuts its cloth anew.
    by: Option<hang::PutBy>,
    skin: skin::Cache,
    /// The guide lines as places on the cloth, like `Seeing::lines`.
    guides: Option<garment::Guides>,
    /// Pieces the edit at hand turned over, face for back: each is drawn as its mirror image.
    turned: Vec<cc_core::doc::Id>,
    /// Pieces the edit at hand placed elsewhere and moved where they hang, cloth and all: the cloth cut
    /// anew goes on from where theirs is now.
    kept: Vec<cc_core::doc::Id>,
}

impl Working {
    pub fn forget(&mut self) {
        *self = Working::default();
    }

    pub fn forget_cloth(&mut self) {
        self.by = None;
        self.turned.clear();
        self.kept.clear();
    }
}

fn refused(message: &str) -> CommandError {
    CommandError::refused(message)
}

fn triple(p: Vec3) -> Json {
    Json::Arr(vec![Json::f32(p.x), Json::f32(p.y), Json::f32(p.z)])
}

impl Session {
    pub(super) fn edit_design(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.edit_on_garment(id, a)
            .or_else(|| self.edit_skin(id, a))
            .or_else(|| self.edit_folds(id, a))
            .or_else(|| self.edit_drafts(id, a))
            .or_else(|| self.edit_blocks(id, a))
    }

    pub(super) fn query_design(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.query_on_garment(id, a)
            .or_else(|| self.query_skin(id, a))
            .or_else(|| self.query_folds(id, a))
            .or_else(|| self.query_blocks(id, a))
    }

    pub(super) fn session_design(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.session_hang(id, a)
    }

    /// After an edit, before it is committed: a piece that was put somewhere else in its own way no longer
    /// starts in the shape it had on the body.
    pub(super) fn forms_follow(&mut self, before: &Document, command: &str) {
        const PUT: [&str; 6] = [
            "pattern.arrange",
            "arrange.on-point",
            "arrange.adjust",
            "arrange.flat",
            "arrange.at",
            "arrange.auto",
        ];
        if !PUT.contains(&command) || self.doc.design.forms.is_empty() {
            return;
        }
        let doc = &mut self.doc;
        let stays = |id| match (before.pattern(id), doc.patterns.iter().find(|p| p.id == id)) {
            (Some(p), Some(q)) => p.placement == q.placement,
            _ => true,
        };
        doc.design.forms.retain(|f| stays(f.0));
    }
}
