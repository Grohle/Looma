//! A table of sizes kept with the garment: several sizes of a sizing standard at once, the mannequin's
//! own measurements under a label, or a table brought from a spreadsheet; the mannequin is put in any
//! of them. The table is a list of measurements and nothing else: a row is worn by giving the mannequin
//! its numbers.

use super::super::Session;
use crate::command::{Args, CommandError, CommandResult};
use crate::sizes;
use cc_core::doc::{limits, Avatar, Body};
use cc_core::figure::{detail_index, SizeRow, DETAILS, DETAIL_COUNT, INSEAM, MAX_ROWS};
use cc_core::json::Json;
use cc_core::project::clean_name;

const MAIN: [&str; 5] = ["height", "bust", "waist", "hip", "inseam"];

fn row_of(av: &Avatar, label: &str) -> SizeRow {
    SizeRow {
        label: clean_name(label),
        body: av.body,
        height: av.height,
        bust: av.bust,
        waist: av.waist,
        hip: av.hip,
        inseam: av.inseam,
        details: av.figure.details,
    }
}

fn limits_of(key: &str) -> (f32, f32) {
    match key {
        "height" => limits::HEIGHT,
        "inseam" => INSEAM,
        _ => limits::GIRTH,
    }
}

fn slot<'a>(row: &'a mut SizeRow, key: &str) -> &'a mut f32 {
    match key {
        "height" => &mut row.height,
        "bust" => &mut row.bust,
        "waist" => &mut row.waist,
        "hip" => &mut row.hip,
        _ => &mut row.inseam,
    }
}

/// Whether the mannequin is in this size now.
fn wears(av: &Avatar, row: &SizeRow) -> bool {
    av.custom.is_none() && row_of(av, &row.label) == *row
}

/// A table written as comma-separated values: a line of names, then a size a line. What a size does not
/// give is taken from the mannequin, or from the body it comes as when the size is of the other one.
pub fn read_csv(text: &str, mannequin: &Avatar) -> Result<Vec<SizeRow>, CommandError> {
    let body = mannequin.body;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines.next().ok_or_else(|| CommandError::bad("the table is empty"))?;
    let split = [';', '\t', ','].into_iter().find(|&c| header.contains(c)).unwrap_or(',');
    let cells = |line: &str| -> Vec<String> {
        line.split(split).map(|c| c.trim().trim_matches('"').trim().to_string()).collect()
    };
    let names: Vec<String> = cells(header).into_iter().map(|n| n.to_ascii_lowercase()).collect();
    let column = |name: &str| names.iter().position(|n| n == name);
    let label = column("size").or_else(|| column("label")).ok_or_else(|| {
        CommandError::bad(
            "the first line names the columns, and one of them is size: size,height,bust,waist,hip,inseam",
        )
    })?;
    for name in &names {
        let known = ["size", "label", "body"].contains(&name.as_str())
            || MAIN.contains(&name.as_str())
            || detail_index(name).is_some();
        if !known {
            return Err(CommandError::bad(format!("'{name}' is not a measurement of the mannequin")));
        }
    }
    let mut rows: Vec<SizeRow> = Vec::new();
    for (n, line) in lines.enumerate() {
        let at = n + 2;
        let values = cells(line);
        let cell = |k: usize| values.get(k).map(String::as_str).filter(|v| !v.is_empty());
        let name = cell(label).ok_or_else(|| CommandError::bad(format!("line {at} names no size")))?;
        let body = match column("body").and_then(cell) {
            Some(b) => Body::from_key(&b.to_ascii_lowercase())
                .ok_or_else(|| CommandError::bad(format!("line {at}: '{b}' is not female or male")))?,
            None => body,
        };
        let mut row = if body == mannequin.body {
            row_of(mannequin, name)
        } else {
            row_of(&Avatar::preset(body), name)
        };
        row.details = [None; DETAIL_COUNT];
        let number = |key: &str, (lo, hi): (f32, f32)| -> Result<Option<f32>, CommandError> {
            let Some(text) = column(key).and_then(cell) else { return Ok(None) };
            match text.replace(',', ".").parse::<f32>() {
                Ok(v) if v.is_finite() && v >= lo && v <= hi => Ok(Some(v)),
                _ => Err(CommandError::bad(format!(
                    "line {at}: {key} of {text} mm is not between {lo} and {hi}"
                ))),
            }
        };
        for key in MAIN {
            if let Some(v) = number(key, limits_of(key))? {
                *slot(&mut row, key) = v;
            }
        }
        for (k, d) in DETAILS.iter().enumerate() {
            row.details[k] = number(d.key, d.limits)?;
        }
        if rows.iter().any(|r| r.label.eq_ignore_ascii_case(&row.label)) {
            return Err(CommandError::bad(format!("line {at}: the size {} is there twice", row.label)));
        }
        rows.push(row);
    }
    if rows.is_empty() {
        return Err(CommandError::bad("the table has no sizes"));
    }
    if rows.len() > MAX_ROWS {
        return Err(CommandError::bad(format!("a table holds at most {MAX_ROWS} sizes")));
    }
    Ok(rows)
}

/// The table as comma-separated values, with a column for each detailed measurement a size asks for.
pub fn write_csv(rows: &[SizeRow]) -> String {
    let used: Vec<usize> =
        (0..DETAIL_COUNT).filter(|&k| rows.iter().any(|r| r.details[k].is_some())).collect();
    let mut out = String::from("size,body,height,bust,waist,hip,inseam");
    for &k in &used {
        out += &format!(",{}", DETAILS[k].key);
    }
    out.push('\n');
    let quoted =
        |s: &str| if s.contains([',', '"']) { format!("\"{}\"", s.replace('"', "")) } else { s.to_string() };
    for r in rows {
        out += &format!(
            "{},{},{},{},{},{},{}",
            quoted(&r.label),
            r.body.key(),
            r.height,
            r.bust,
            r.waist,
            r.hip,
            r.inseam
        );
        for &k in &used {
            out += &format!(",{}", r.details[k].map_or(String::new(), |v| v.to_string()));
        }
        out.push('\n');
    }
    out
}

impl Session {
    pub(super) fn edit_size_table(&mut self, id: &str, a: &Args<'_>) -> Option<CommandResult> {
        let result = match id {
            "avatar.table-add" => self.table_add(a),
            "avatar.table-set" => self.table_set(a),
            "avatar.table-remove" => self.table_remove(a),
            "avatar.wear" => self.wear(a),
            "avatar.load-table" => self.load_table(a),
            _ => return self.edit_skins(id, a),
        };
        Some(result.map(|()| self.table_json()))
    }

    pub(super) fn query_table(&mut self, id: &str) -> Option<CommandResult> {
        if id != "avatar.table" {
            return self.query_skins(id);
        }
        let rows = &self.doc.avatar.figure.table;
        if rows.is_empty() {
            return Some(Err(CommandError::refused("the garment keeps no sizes yet")));
        }
        Some(Ok(self
            .table_json()
            .with("text", Json::str(write_csv(rows)))
            .with("extension", Json::str("csv"))))
    }

    fn table_json(&self) -> Json {
        let av = &self.doc.avatar;
        let worn = av.figure.table.iter().find(|r| wears(av, r));
        Json::obj()
            .with("rows", Json::Arr(av.figure.table.iter().map(SizeRow::to_json).collect()))
            .with("worn", worn.map_or(Json::Null, |r| Json::str(&r.label)))
    }

    fn row_index(&self, a: &Args<'_>) -> Result<usize, CommandError> {
        let label = a.text("size")?.unwrap_or("").trim();
        self.doc
            .avatar
            .figure
            .table
            .iter()
            .position(|r| r.label.eq_ignore_ascii_case(label))
            .ok_or_else(|| CommandError::new("not-found", format!("the garment keeps no size '{label}'")))
    }

    /// Puts a size in the table, in place of one with its label.
    fn keep_row(&mut self, row: SizeRow) -> Result<(), CommandError> {
        let table = &mut self.doc.avatar.figure.table;
        match table.iter().position(|r| r.label.eq_ignore_ascii_case(&row.label)) {
            Some(k) => table[k] = row,
            None if table.len() < MAX_ROWS => table.push(row),
            None => return Err(CommandError::refused(format!("a table holds at most {MAX_ROWS} sizes"))),
        }
        Ok(())
    }

    fn table_add(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        let Some(standard) = a.text("standard")? else {
            if self.doc.avatar.custom.is_some() {
                return Err(CommandError::refused(
                    "this mannequin was imported from a file; its measurements cannot be worn by the built-in one as they are",
                ));
            }
            let table = &self.doc.avatar.figure.table;
            let free = (table.len() + 1..).map(|n| format!("{} {n}", self.language.pick("Size", "Talla")));
            let free = free.into_iter().find(|l| !table.iter().any(|r| r.label.eq_ignore_ascii_case(l)));
            let label = match a.text("size")? {
                Some(l) if !l.trim().is_empty() => l.to_string(),
                _ => free.unwrap_or_default(),
            };
            let row = row_of(&self.doc.avatar, &label);
            return self.keep_row(row);
        };
        let labels: Vec<String> = match a.text("sizes")? {
            Some(list) if !list.trim().is_empty() => {
                list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
            }
            _ => sizes::labels(standard),
        };
        if labels.is_empty() {
            // The standard is unknown: finding a size of it says which there are.
            sizes::find(standard, "").map_err(CommandError::bad)?;
        }
        let mut base = Avatar { custom: None, ..self.doc.avatar.clone() };
        base.figure = base.figure.for_another_size();
        for label in labels {
            let size = sizes::find(standard, &label).map_err(CommandError::bad)?;
            let mut row = row_of(&base, &label);
            row.body = Body::from_key(&size.body).unwrap_or(row.body);
            for (key, value) in [
                ("height", size.height),
                ("bust", size.bust),
                ("waist", size.waist),
                ("hip", size.hip),
                ("inseam", size.inseam),
            ] {
                if let Some(v) = value {
                    let (lo, hi) = limits_of(key);
                    *slot(&mut row, key) = v.clamp(lo, hi);
                }
            }
            self.keep_row(row)?;
        }
        Ok(())
    }

    fn table_set(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        let k = self.row_index(a)?;
        let worn = wears(&self.doc.avatar, &self.doc.avatar.figure.table[k]);
        let mut row = self.doc.avatar.figure.table[k].clone();
        for key in MAIN {
            let (lo, hi) = limits_of(key);
            if let Some(v) = a.number(key, lo, hi)? {
                *slot(&mut row, key) = v;
            }
        }
        if let Some(name) = a.text("name")? {
            let name = clean_name(name);
            let table = &self.doc.avatar.figure.table;
            if table.iter().enumerate().any(|(i, r)| i != k && r.label.eq_ignore_ascii_case(&name)) {
                return Err(CommandError::refused(format!("the table already has a size '{name}'")));
            }
            row.label = name;
        }
        if worn {
            self.put_on(&row);
        }
        self.doc.avatar.figure.table[k] = row;
        Ok(())
    }

    fn table_remove(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        if a.has("size") {
            let k = self.row_index(a)?;
            self.doc.avatar.figure.table.remove(k);
        } else {
            self.doc.avatar.figure.table.clear();
        }
        Ok(())
    }

    fn wear(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        let k = self.row_index(a)?;
        let row = self.doc.avatar.figure.table[k].clone();
        self.put_on(&row);
        Ok(())
    }

    /// The mannequin in a size of the table.
    fn put_on(&mut self, row: &SizeRow) {
        let av = &mut self.doc.avatar;
        av.custom = None;
        av.figure.forget_file();
        av.body = row.body;
        (av.height, av.bust, av.waist, av.hip, av.inseam) =
            (row.height, row.bust, row.waist, row.hip, row.inseam);
        av.figure.details = row.details;
    }

    fn load_table(&mut self, a: &Args<'_>) -> Result<(), CommandError> {
        let rows = read_csv(a.text("text")?.unwrap_or(""), &self.doc.avatar)?;
        self.doc.avatar.figure.table = rows;
        Ok(())
    }
}
