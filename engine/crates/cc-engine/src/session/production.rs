//! Commands on `doc.production`: colourways, sizes, measures, the marker, materials, and the files
//! that go to and come from other people.

use super::Session;
use crate::command::{Args, CommandError, CommandResult};
use cc_core::doc::Id;
use cc_core::json::Json;

pub(crate) mod bom;
pub(crate) mod colorways;
pub(crate) mod files;
mod fold;
mod lines;
pub(crate) mod marker;
pub(crate) mod measures;
pub(crate) mod pieces;
pub(crate) mod remnants;
pub(crate) mod sizes;

fn refused(message: impl Into<String>) -> CommandError {
    CommandError::refused(message)
}

fn ok() -> CommandResult {
    Ok(Json::obj())
}

/// A cell of a CSV table. One that starts like a formula is one to a spreadsheet: a quote keeps it text.
fn csv(text: &str) -> String {
    let text = if text.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{text}")
    } else {
        text.to_string()
    };
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn text_file(text: String, extension: &str) -> CommandResult {
    Ok(Json::obj().with("text", Json::str(text)).with("extension", Json::str(extension)))
}

/// A file that is not text: its bytes in base64.
pub(crate) fn binary_file(bytes: &[u8], extension: &str) -> CommandResult {
    Ok(Json::obj()
        .with("data", Json::str(cc_core::base64::encode(bytes)))
        .with("extension", Json::str(extension)))
}

fn ids(list: impl IntoIterator<Item = Id>) -> Json {
    Json::Arr(list.into_iter().map(Json::from).collect())
}

impl Session {
    pub(super) fn edit_production(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.edit_colorways(id, a)
            .or_else(|| self.edit_sizes(id, a))
            .or_else(|| self.edit_measures(id, a))
            .or_else(|| self.edit_marker(id, a))
            .or_else(|| self.edit_pieces(id, a))
            .or_else(|| self.edit_lines(id, a))
            .or_else(|| self.edit_remnants(id, a))
            .or_else(|| self.edit_bom(id, a))
            .or_else(|| self.edit_files(id, a))
    }

    pub(super) fn query_production(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        self.query_colorways(id, a)
            .or_else(|| self.query_sizes(id, a))
            .or_else(|| self.query_measures(id, a))
            .or_else(|| self.query_marker(id, a))
            .or_else(|| self.query_bom(id, a))
            .or_else(|| self.query_files(id, a))
    }
}

#[cfg(test)]
pub(in crate::session) mod bench {
    //! What the tests of these commands share.

    use super::*;
    use cc_core::doc::{Document, Pattern};

    pub struct Bench(pub Session);

    impl Bench {
        pub fn new() -> Bench {
            let mut s = Session::new();
            s.body_cell = 30.0;
            Bench(s)
        }

        pub fn run(&mut self, id: &str, args: &str) -> Json {
            let args = Json::parse(args).unwrap_or_else(|e| panic!("{id}: {args}: {e}"));
            let out = self.0.execute(id, &args).unwrap_or_else(|e| panic!("{id} {args:?}: {e}"));
            // Whatever a command leaves can be saved and read back the same.
            let text = self.0.project_text();
            assert_eq!(&cc_core::project::read(&text).unwrap(), self.0.doc(), "after {id}");
            out
        }

        pub fn fails(&mut self, id: &str, args: &str) -> String {
            let before = self.0.doc().clone();
            let error = self.0.execute(id, &Json::parse(args).unwrap());
            assert_eq!(self.0.doc(), &before, "{id} failed and left something");
            error.expect_err(&format!("{id} {args} should fail")).message
        }

        /// A rectangle; its id and its points: bottom left, bottom right, top right, top left.
        pub fn piece(&mut self, w: f32, h: f32) -> (Id, Vec<Id>) {
            self.run("pattern.add-rectangle", &format!(r#"{{"width":{w},"height":{h}}}"#));
            let p = self.doc().patterns.last().unwrap();
            (p.id, p.points.iter().map(|q| q.id).collect())
        }

        pub fn doc(&self) -> &Document {
            self.0.doc()
        }

        pub fn pattern(&self, id: Id) -> &Pattern {
            self.doc().pattern(id).unwrap()
        }
    }

    pub fn id(json: &Json, key: &str) -> Id {
        json.get(key).and_then(Json::as_u32).unwrap_or_else(|| panic!("no {key} in {json:?}"))
    }

    pub fn num(json: &Json, key: &str) -> f32 {
        json.get(key).and_then(Json::as_f32).unwrap_or_else(|| panic!("no {key} in {json:?}"))
    }

    pub fn text<'a>(json: &'a Json, key: &str) -> &'a str {
        json.get(key).and_then(Json::as_str).unwrap_or_else(|| panic!("no {key}"))
    }
}
