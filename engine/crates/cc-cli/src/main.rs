//! `looma-cli`: every command of the engine from a terminal, and the MCP server.
//!
//! The command line holds no logic of its own: it reads a project file into a session, runs
//! commands from the registry, and writes the result. What it can do is what the registry lists.

mod mcp;

use cc_engine::command::{Effect, ParamKind};
use cc_engine::registry::{self, COMMANDS};
use cc_engine::{CommandSpec, Json, Session, VERSION};
use std::io::Write;
use std::process::ExitCode;

const USAGE: &str = "\
looma-cli - garment design from the command line

USAGE
  looma-cli new <file.looma> [--block <name>] [--body female|male] [--name <text>]
  looma-cli run <file.looma> <command> [--<argument> <value> ...] [--json '<object>'] [--dry-run]
  looma-cli batch <file.looma> <script.json> [--dry-run]
  looma-cli inspect <file.looma> [--json]
  looma-cli doctor <file.looma> [--json]
  looma-cli render <file.looma> -o <image.png> [--view front|back|left|right|three-quarter]
                          [--size <W>x<H>] [--frames <n>] [--wireframe] [--look <settings.json>]
                          [--map strain|stress|pressure|distance|fit] [--transparent] [--turntable <n>]
  looma-cli export <file.looma> -o <file.repack|.obj|.glb|.stl|.ply|.svg|.dxf|.dwg|.plt|.pdf|.csv> [--avatar] [--frames <n>]
  looma-cli commands [--json]
  looma-cli help <command>
  looma-cli catalog [<words>...] [--area <area>] [--limit <n>] [--json]
  looma-cli catalog stats [--json]
  looma-cli mcp
  looma-cli --version

`run` executes one command of the registry on a project and saves the project if the command
changed it. Commands that import a 3D model (avatar.import, prop.add) take it as --file <path>. `batch` does the same with a JSON list of [command, arguments] pairs. `render` and
`export` to OBJ drape the garment first: until it rests, or for --frames frames (0 shows the
pieces as arranged).

Lengths are millimetres and angles degrees, everywhere.

EXIT STATUS
  0 success, 1 the command failed, 2 the command line was wrong.
";

/// A failure with its exit status: 2 for a wrong command line, 1 for everything else.
struct Failure {
    status: u8,
    message: String,
}

fn usage(message: impl Into<String>) -> Failure {
    Failure { status: 2, message: message.into() }
}

fn failed(message: impl Into<String>) -> Failure {
    Failure { status: 1, message: message.into() }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(f) => {
            eprintln!("looma-cli: {}", f.message);
            if f.status == 2 {
                eprintln!("Try 'looma-cli --help'.");
            }
            ExitCode::from(f.status)
        }
    }
}

/// Positional arguments and `--options` of a command line. An option listed in `flags` takes no
/// value; every other option takes the next argument as its value.
struct Parsed {
    positional: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

fn parse(args: &[String], flags: &[&str]) -> Result<Parsed, Failure> {
    let mut parsed = Parsed { positional: Vec::new(), options: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "-o" || a.starts_with("--") {
            let name = if a == "-o" { "output".to_string() } else { a[2..].to_string() };
            if name.is_empty() {
                parsed.positional.extend(args[i + 1..].iter().cloned());
                break;
            }
            if flags.contains(&name.as_str()) {
                parsed.options.push((name, None));
            } else {
                let value = args.get(i + 1).ok_or_else(|| usage(format!("--{name} needs a value")))?;
                parsed.options.push((name, Some(value.clone())));
                i += 1;
            }
        } else {
            parsed.positional.push(a.clone());
        }
        i += 1;
    }
    Ok(parsed)
}

impl Parsed {
    fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.options.iter().rev().find(|(n, _)| n == name).and_then(|(_, v)| v.as_deref())
    }

    fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, Failure> {
        match self.value(name) {
            None => Ok(None),
            Some(v) => {
                v.parse().map(Some).map_err(|_| usage(format!("--{name} must be a number, not '{v}'")))
            }
        }
    }

    fn allow(&self, known: &[&str]) -> Result<(), Failure> {
        match self.options.iter().find(|(n, _)| !known.contains(&n.as_str())) {
            Some((n, _)) => Err(usage(format!("unknown option --{n}"))),
            None => Ok(()),
        }
    }

    fn file(&self, what: &str) -> Result<&str, Failure> {
        self.positional.first().map(String::as_str).ok_or_else(|| usage(format!("which project? {what}")))
    }
}

fn open(path: &str) -> Result<Session, Failure> {
    let text = std::fs::read_to_string(path).map_err(|e| failed(format!("cannot read {path}: {e}")))?;
    let mut session = Session::new();
    session.load(&text).map_err(|e| failed(format!("{path}: {e}")))?;
    Ok(session)
}

/// Writes a file through a temporary neighbour, so a failure never leaves half a file behind.
fn write_file(path: &str, bytes: &[u8]) -> Result<(), Failure> {
    let tmp = format!("{path}.tmp-{}", std::process::id());
    let result = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result.map_err(|e| failed(format!("cannot write {path}: {e}")))
}

fn print(text: &str) -> Result<(), Failure> {
    let mut out = std::io::stdout().lock();
    // A closed pipe (`| head`) is not an error worth reporting.
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
    Ok(())
}

fn dispatch(args: &[String]) -> Result<(), Failure> {
    let Some(command) = args.first() else {
        return print(USAGE);
    };
    let rest = &args[1..];
    match command.as_str() {
        "--help" | "-h" | "help" if rest.is_empty() => print(USAGE),
        "--version" | "-V" => print(&format!("looma-cli {VERSION}\n")),
        "help" => help(&rest[0]),
        "new" => new(rest),
        "run" => run(rest),
        "batch" => batch(rest),
        "inspect" | "doctor" => read_only(command, rest),
        "render" => render(rest),
        "export" => export(rest),
        "commands" => commands(rest),
        "catalog" => catalog(rest),
        "mcp" => mcp::serve().map_err(failed),
        other => Err(usage(format!("unknown command '{other}'"))),
    }
}

fn new(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &[])?;
    p.allow(&["block", "body", "name"])?;
    let path = p.file("looma-cli new <file.looma>")?;
    if std::path::Path::new(path).exists() {
        return Err(failed(format!("{path} already exists")));
    }
    let mut session = Session::new();
    let mut start = Json::obj();
    if let Some(name) = p.value("name") {
        start.set("name", Json::str(name));
    }
    if let Some(body) = p.value("body") {
        start.set("body", Json::str(body));
    }
    session.execute("project.new", &start).map_err(|e| failed(e.message))?;
    if let Some(block) = p.value("block") {
        session
            .execute("block.add", &Json::obj().with("block", Json::str(block)))
            .map_err(|e| failed(e.message))?;
    }
    write_file(path, session.save().as_bytes())?;
    print(&format!(
        "{path}: {} patterns, {} seams\n",
        session.doc().patterns.len(),
        session.doc().seams.len()
    ))
}

/// Turns `--name value` pairs into the JSON arguments of a command, by each parameter's kind.
fn arguments(spec: &CommandSpec, p: &Parsed) -> Result<Json, Failure> {
    let mut args = match p.value("json") {
        Some(text) => Json::parse(text).map_err(|e| usage(format!("--json: {e}")))?,
        None => Json::obj(),
    };
    if args.as_object().is_none() {
        return Err(usage("--json must be an object"));
    }
    for (name, value) in &p.options {
        if name == "json" || name == "dry-run" {
            continue;
        }
        // A command that takes a model file as base64 `data` takes it here as a path.
        if name == "file" && spec.params.iter().any(|q| q.name == "data") {
            let path = value.as_deref().unwrap_or("");
            let bytes = std::fs::read(path).map_err(|e| failed(format!("cannot read {path}: {e}")))?;
            args.set("data", Json::str(cc_core::base64::encode(&bytes)));
            if args.get("name").is_none() && spec.params.iter().any(|q| q.name == "name") {
                let file_name =
                    std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or("model");
                args.set("name", Json::str(file_name));
            }
            continue;
        }
        // And one that takes a text file's content, the same way.
        if name == "file" && spec.params.iter().any(|q| q.name == "text") {
            let path = value.as_deref().unwrap_or("");
            let text =
                std::fs::read_to_string(path).map_err(|e| failed(format!("cannot read {path}: {e}")))?;
            args.set("text", Json::str(&text));
            continue;
        }
        let key = name.replace('-', "_");
        let param = spec.params.iter().find(|q| q.name == key).ok_or_else(|| {
            let known: Vec<String> =
                spec.params.iter().map(|q| format!("--{}", q.name.replace('_', "-"))).collect();
            usage(format!(
                "{} has no option --{name} (it takes: {})",
                spec.id,
                if known.is_empty() { "none".into() } else { known.join(" ") }
            ))
        })?;
        let text = value.as_deref().unwrap_or("true");
        let bad = |what: &str| usage(format!("--{name} must be {what}, not '{text}'"));
        let json = match param.kind {
            ParamKind::Length | ParamKind::Angle | ParamKind::Number => {
                Json::num(text.parse::<f64>().map_err(|_| bad("a number"))?)
            }
            ParamKind::Integer | ParamKind::Id => {
                Json::int(text.parse::<i64>().map_err(|_| bad("a whole number"))?)
            }
            ParamKind::Bool => match text {
                "true" | "yes" | "1" => Json::Bool(true),
                "false" | "no" | "0" => Json::Bool(false),
                _ => return Err(bad("true or false")),
            },
            ParamKind::Text | ParamKind::Choice(_) | ParamKind::Color => Json::str(text),
            ParamKind::Ids => Json::parse(text).map_err(|_| bad("a JSON list of ids"))?,
            ParamKind::Points => Json::parse(text).map_err(|_| bad("a JSON list of [x, y] points"))?,
            ParamKind::Places => Json::parse(text).map_err(|_| bad("a JSON list of [x, y, z] places"))?,
        };
        args.set(&key, json);
    }
    Ok(args)
}

fn run(args: &[String]) -> Result<(), Failure> {
    // Boolean parameters may be given bare (`--avatar`), so they count as flags when the next
    // word is not a value of theirs.
    let id = args.get(1).ok_or_else(|| usage("which command? looma-cli run <file> <command>"))?;
    let spec = registry::find(id)
        .ok_or_else(|| usage(format!("there is no command '{id}' (see 'looma-cli commands')")))?;
    let mut flags: Vec<String> = vec!["dry-run".into()];
    for q in spec.params.iter().filter(|q| q.kind == ParamKind::Bool) {
        let option = q.name.replace('_', "-");
        let given_value = args.windows(2).any(|w| {
            w[0] == format!("--{option}")
                && matches!(w[1].as_str(), "true" | "false" | "yes" | "no" | "0" | "1")
        });
        if !given_value {
            flags.push(option);
        }
    }
    let flag_refs: Vec<&str> = flags.iter().map(String::as_str).collect();
    let p = parse(args, &flag_refs)?;
    let path = p.file("looma-cli run <file> <command>")?;
    let mut session = open(path)?;
    let json = arguments(spec, &p)?;
    let result = session.execute(spec.id, &json).map_err(|e| failed(e.message))?;
    finish(&mut session, path, spec.effect == Effect::Edit || spec.id == "project.new", p.flag("dry-run"))?;
    print(&result.to_pretty())
}

fn finish(session: &mut Session, path: &str, may_have_changed: bool, dry_run: bool) -> Result<(), Failure> {
    if may_have_changed && session.is_dirty() && !dry_run {
        write_file(path, session.save().as_bytes())?;
    }
    Ok(())
}

fn batch(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["dry-run"])?;
    p.allow(&["dry-run"])?;
    let path = p.file("looma-cli batch <file> <script.json>")?;
    let script_path =
        p.positional.get(1).ok_or_else(|| usage("which script? looma-cli batch <file> <script.json>"))?;
    let text = std::fs::read_to_string(script_path)
        .map_err(|e| failed(format!("cannot read {script_path}: {e}")))?;
    let script = Json::parse(&text).map_err(|e| failed(format!("{script_path}: {e}")))?;
    let steps = script
        .as_array()
        .ok_or_else(|| failed(format!("{script_path}: a script is a list of [command, arguments] pairs")))?;
    let mut session = open(path)?;
    let mut results = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let (id, step_args) = match step.as_array() {
            Some([id]) => (id.as_str(), Json::obj()),
            Some([id, a]) => (id.as_str(), a.clone()),
            _ => (None, Json::Null),
        };
        let id = id.ok_or_else(|| {
            failed(format!("{script_path}: step {} is not a [command, arguments] pair", i + 1))
        })?;
        // All or nothing: the project is only written if every step succeeds.
        let result = session
            .execute(id, &step_args)
            .map_err(|e| failed(format!("step {} ({id}): {}", i + 1, e.message)))?;
        results.push(result);
    }
    finish(&mut session, path, true, p.flag("dry-run"))?;
    print(&Json::Arr(results).to_pretty())
}

fn read_only(command: &str, args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["json"])?;
    p.allow(&["json"])?;
    let path = p.file("looma-cli inspect <file>")?;
    let mut session = open(path)?;
    let result = session.execute(command, &Json::obj()).map_err(|e| failed(e.message))?;
    if p.flag("json") {
        return print(&result.to_pretty());
    }
    let mut out = String::new();
    let num = |j: &Json, k: &str| j.get(k).and_then(Json::as_f64).unwrap_or(0.0);
    let text = |j: &Json, k: &str| j.get(k).and_then(Json::as_str).unwrap_or("").to_string();
    if command == "doctor" {
        let issues = result.get("issues").and_then(Json::as_array).unwrap_or(&[]);
        if issues.is_empty() {
            out.push_str("No problems found.\n");
        }
        for issue in issues {
            let message = issue.get("message").and_then(|m| m.get("en")).and_then(Json::as_str).unwrap_or("");
            out.push_str(&format!("{:8} {message}\n", text(issue, "severity")));
        }
        return print(&out);
    }
    let doc = session.doc();
    out.push_str(&format!("{} ({})\n", doc.name, path));
    out.push_str(&format!("\nPatterns ({})\n", doc.patterns.len()));
    for pattern in result.get("patterns").and_then(Json::as_array).unwrap_or(&[]) {
        out.push_str(&format!(
            "  #{:<4} {:<20} {:>6.0} x {:<6.0} mm  area {:>7.0} cm2  {} edges\n",
            num(pattern, "id"),
            text(pattern, "name"),
            num(pattern, "width"),
            num(pattern, "height"),
            num(pattern, "area") / 100.0,
            pattern.get("edges").and_then(Json::as_array).map_or(0, <[Json]>::len),
        ));
    }
    out.push_str(&format!("\nSeams ({})\n", doc.seams.len()));
    for seam in result.get("seams").and_then(Json::as_array).unwrap_or(&[]) {
        out.push_str(&format!(
            "  #{:<4} {} ({:.0} mm) to {} ({:.0} mm)\n",
            num(seam, "id"),
            text(seam, "a"),
            num(seam, "lengthA"),
            text(seam, "b"),
            num(seam, "lengthB")
        ));
    }
    out.push_str(&format!("\nFabrics ({})\n", doc.fabrics.len()));
    for f in &doc.fabrics {
        out.push_str(&format!("  #{:<4} {:<20} {:.0} g/m2\n", f.id, f.name, f.weight));
    }
    let a = &doc.avatar;
    out.push_str(&format!(
        "\nMannequin: {}, height {:.0}, bust {:.0}, waist {:.0}, hip {:.0} mm\n",
        a.body.key(),
        a.height,
        a.bust,
        a.waist,
        a.hip
    ));
    print(&out)
}

/// Drapes until rest, or for exactly `frames` frames when given. Reports what happened on stderr.
fn drape(session: &mut Session, frames: Option<u32>) -> Result<(), Failure> {
    let result = match frames {
        Some(0) => session.execute("sim.reset", &Json::obj()),
        Some(n) => {
            let mut left = n;
            let mut last = Ok(Json::obj());
            while left > 0 && last.is_ok() {
                let chunk = left.min(600);
                last = session.execute("sim.step", &Json::obj().with("frames", chunk.into()));
                left -= chunk;
            }
            last
        }
        None => session.execute("sim.drape", &Json::obj()),
    }
    .map_err(|e| failed(e.message))?;
    let get = |k: &str| result.get(k).and_then(Json::as_f64).unwrap_or(0.0);
    eprintln!(
        "draped {:.1} s: {} points, seams {:.1} mm apart at most, moving {:.0} mm/s",
        get("seconds"),
        get("points"),
        get("seamGapMax"),
        get("speed")
    );
    Ok(())
}

fn render(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["wireframe", "transparent"])?;
    p.allow(&["output", "view", "size", "frames", "wireframe", "look", "map", "transparent", "turntable"])?;
    let path = p.file("looma-cli render <file> -o <image.png>")?;
    let output = p.value("output").ok_or_else(|| usage("where to? give -o <image.png>"))?;
    let (width, height) = match p.value("size") {
        None => (900, 1200),
        Some(s) => {
            let parts: Vec<u32> = s.split('x').filter_map(|v| v.parse().ok()).collect();
            match parts[..] {
                [w, h] if (16..=4096).contains(&w) && (16..=4096).contains(&h) => (w, h),
                _ => return Err(usage("--size must look like 900x1200, each side from 16 to 4096")),
            }
        }
    };
    let view = p.value("view").unwrap_or("three-quarter");
    if !["front", "back", "left", "right", "three-quarter"].contains(&view) {
        return Err(usage("--view must be front, back, left, right or three-quarter"));
    }
    let mut session = open(path)?;
    if !session.doc().patterns.is_empty() {
        drape(&mut session, p.number("frames")?)?;
    }
    let mut run = |command: &str, args: &Json| session.execute(command, args).map_err(|e| failed(e.message));
    if let Some(look) = p.value("look") {
        let text = std::fs::read_to_string(look).map_err(|e| failed(format!("cannot read {look}: {e}")))?;
        run("view.load-settings", &Json::obj().with("text", text.into()))?;
    }
    if let Some(map) = p.value("map") {
        run("view.map", &Json::obj().with("map", map.into()))?;
        // The quick simulator's own stretch is not the garment's.
        if p.number("frames")? != Some(0) && map != "distance" {
            run("map.settle", &Json::obj())?;
        }
    }
    let turn: Option<u32> = p.number("turntable")?;
    if turn.is_none() && !p.flag("transparent") {
        let png = session.snapshot(view, width, height, p.flag("wireframe"));
        return write_file(output, &png);
    }
    if p.flag("wireframe") {
        run("view.style", &Json::obj().with("garment", "mesh".into()).with("mannequin", "mesh".into()))?;
    }
    let shot = Json::obj()
        .with("width", width.into())
        .with("height", height.into())
        .with("transparent", p.flag("transparent").into());
    let Some(count) = turn else {
        let made = run("picture.render", &shot.with("side", view.into()))?;
        return write_file(output, &first_file(&made)?);
    };
    // One after another, so that a long turn needs no more memory than one picture.
    let stem = output.strip_suffix(".png").unwrap_or(output);
    for k in 1..=count {
        let one = shot.clone().with("count", count.into()).with("frame", k.into());
        write_file(&format!("{stem}-{k:03}.png"), &first_file(&run("picture.turntable", &one)?)?)?;
    }
    Ok(())
}

/// The bytes of the first picture a command made.
fn first_file(result: &Json) -> Result<Vec<u8>, Failure> {
    let files = result.get("files").and_then(Json::as_array).unwrap_or(&[]);
    let data = files.first().and_then(|f| f.get("data")).and_then(Json::as_str).unwrap_or("");
    cc_core::base64::decode(data).map_err(|e| failed(format!("the picture came out wrong: {e}")))
}

fn export(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["avatar"])?;
    p.allow(&["output", "avatar", "frames"])?;
    let path =
        p.file("looma-cli export <file> -o <file.repack|.obj|.glb|.stl|.ply|.svg|.dxf|.dwg|.plt|.pdf|.csv>")?;
    let output = p.value("output").ok_or_else(|| {
        usage("where to? give -o <file.repack|.obj|.glb|.stl|.ply|.svg|.dxf|.dwg|.plt|.pdf|.csv>")
    })?;
    let extension =
        std::path::Path::new(output).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut session = open(path)?;
    let (id, args, worn) = cc_engine::export::by_extension(&extension, p.flag("avatar"))
        .ok_or_else(|| usage(format!("the output must end in {}", cc_engine::export::EXTENSIONS)))?;
    if worn {
        drape(&mut session, p.number("frames")?)?;
    }
    let result = session.execute(id, &args).map_err(|e| failed(e.message))?;
    write_file(output, &cc_engine::export::bytes_of(&result))
}

fn commands(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["json"])?;
    p.allow(&["json"])?;
    if p.flag("json") {
        return print(&Json::Arr(COMMANDS.iter().map(CommandSpec::to_json).collect()).to_pretty());
    }
    let mut out = String::new();
    let mut group = "";
    for c in COMMANDS {
        let g = c.id.split('.').next().unwrap_or("");
        if g != group {
            group = g;
            out.push('\n');
        }
        out.push_str(&format!("  {:<30} {}\n", c.id, c.about.0));
    }
    out.push_str("\nSee 'looma-cli help <command>' for a command's arguments.\n");
    print(&out)
}

fn help(id: &str) -> Result<(), Failure> {
    let spec = registry::find(id)
        .ok_or_else(|| usage(format!("there is no command '{id}' (see 'looma-cli commands')")))?;
    let mut out = format!("{} - {}\n\n  {}\n", spec.id, spec.title.0, spec.about.0);
    if !spec.params.is_empty() {
        out.push_str("\nARGUMENTS\n");
    }
    for q in spec.params {
        let kind = match q.kind {
            ParamKind::Choice(options) => options.join("|"),
            k => k.key().to_string(),
        };
        out.push_str(&format!(
            "  --{:<20} {:<10} {}{}\n",
            q.name.replace('_', "-"),
            kind,
            q.about.0,
            if q.required { " (required)" } else { "" }
        ));
    }
    if spec.params.iter().any(|q| q.name == "data") {
        out.push_str("  --file                 path       A model file to read into --data (OBJ, STL, PLY, glTF or GLB).\n");
    }
    out.push_str(&format!(
        "\nlooma-cli run <file.looma> {}{}\n",
        spec.id,
        if spec.params.is_empty() { "" } else { " [arguments]" }
    ));
    print(&out)
}

fn catalog(args: &[String]) -> Result<(), Failure> {
    let p = parse(args, &["json"])?;
    p.allow(&["json", "area", "limit"])?;
    let mut session = Session::new();
    if p.positional.first().map(String::as_str) == Some("stats") && p.positional.len() == 1 {
        let stats = session.execute("catalog.stats", &Json::obj()).map_err(|e| failed(e.message))?;
        if p.flag("json") {
            return print(&stats.to_pretty());
        }
        let n = |j: &Json, k: &str| j.get(k).and_then(Json::as_i64).unwrap_or(0);
        let mut out = format!(
            "{} functions catalogued, {} built in this version, {} not applicable\n\n",
            n(&stats, "entries"),
            n(&stats, "built"),
            n(&stats, "closed")
        );
        for area in stats.get("areas").and_then(Json::as_array).unwrap_or(&[]) {
            out.push_str(&format!(
                "  {:<16} {:>5}  built {:>3}  closed {:>3}\n",
                area.get("area").and_then(Json::as_str).unwrap_or(""),
                n(area, "entries"),
                n(area, "built"),
                n(area, "closed")
            ));
        }
        return print(&out);
    }
    let mut query = Json::obj().with("query", Json::str(p.positional.join(" ")));
    if let Some(area) = p.value("area") {
        query.set("area", Json::str(area));
    }
    if let Some(limit) = p.number::<i64>("limit")? {
        query.set("limit", Json::int(limit));
    }
    let result = session.execute("catalog.search", &query).map_err(|e| failed(e.message))?;
    if p.flag("json") {
        return print(&result.to_pretty());
    }
    let mut out = String::new();
    let entries = result.get("entries").and_then(Json::as_array).unwrap_or(&[]);
    for e in entries {
        let s = |k: &str| e.get(k).and_then(Json::as_str).unwrap_or("");
        let built = e.get("built").and_then(Json::as_bool).unwrap_or(false);
        let closed = e.get("closed").is_some_and(|c| !matches!(c, Json::Null));
        let name = e.get("name").and_then(|n| n.get("en")).and_then(Json::as_str).unwrap_or("");
        out.push_str(&format!(
            "{} {:<44} {}\n    {}\n",
            if built {
                "[built]  "
            } else if closed {
                "[n/a]    "
            } else {
                "[planned]"
            },
            s("key"),
            name,
            s("summary")
        ));
    }
    let total = result.get("total").and_then(Json::as_i64).unwrap_or(0);
    out.push_str(&format!("\n{} of {total} matching functions shown\n", entries.len()));
    print(&out)
}
