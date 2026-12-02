use std::collections::BTreeSet;

const LIB_RS: &str = include_str!("lib.rs");
const TAURI_TS: &str = include_str!("../../app/src/api/tauri.ts");

fn registered_paths() -> Vec<String> {
    let start = LIB_RS.find("generate_handler![").expect("generate_handler! not found") + "generate_handler![".len();
    let end = start + LIB_RS[start..].find("\n  ]").expect("end of the handler list");
    LIB_RS[start..end]
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with("#[") && !l.starts_with("//"))
        .filter_map(|l| l.strip_suffix(','))
        .map(str::to_string)
        .collect()
}

fn registered() -> BTreeSet<String> {
    registered_paths().iter().map(|path| path.rsplit("::").next().unwrap().to_string()).collect()
}

fn invoked() -> BTreeSet<String> {
    TAURI_TS
        .split("call(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_string)
        .collect()
}

#[test]
fn every_registered_command_has_a_caller_in_the_tauri_adapter_and_the_other_way_round() {
    let (rust, ts) = (registered(), invoked());
    assert!(rust.len() > 100 && ts.len() > 100, "the name scan found {} Rust and {} TypeScript commands", rust.len(), ts.len());
    let only_rust: Vec<_> = rust.difference(&ts).collect();
    let only_ts: Vec<_> = ts.difference(&rust).collect();
    assert!(only_rust.is_empty(), "registered in lib.rs but never invoked by app/src/api/tauri.ts: {only_rust:?}");
    assert!(only_ts.is_empty(), "invoked by app/src/api/tauri.ts but not registered in lib.rs: {only_ts:?}");
}

mod contract {
    use std::collections::BTreeSet;
    use std::fmt::Write as _;
    use std::path::{Path, PathBuf};
    use syn::{FnArg, GenericArgument, Item, Pat, PathArguments, ReturnType, Type};

    const GENERATED: &str = "app/src/bindings/commands.ts";
    const NOT_FROM_THE_PAGE: [&str; 6] = ["State", "AppHandle", "Window", "WebviewWindow", "Webview", "Request"];

    struct Command {
        name: String,
        args: Vec<(String, String, bool)>,
        result: String,
    }

    fn src_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    fn camel(snake: &str) -> String {
        let mut out = String::new();
        let mut upper = false;
        for c in snake.chars() {
            if c == '_' {
                upper = true;
            } else if upper {
                out.extend(c.to_uppercase());
                upper = false;
            } else {
                out.push(c);
            }
        }
        out
    }

    fn type_args(seg: &syn::PathSegment) -> Vec<&Type> {
        match &seg.arguments {
            PathArguments::AngleBracketed(a) => a.args.iter().filter_map(|g| if let GenericArgument::Type(t) = g { Some(t) } else { None }).collect(),
            _ => Vec::new(),
        }
    }

    fn ts(ty: &Type, used: &mut BTreeSet<String>) -> String {
        match ty {
            Type::Reference(r) => ts(&r.elem, used),
            Type::Tuple(t) if t.elems.is_empty() => "void".to_string(),
            Type::Tuple(t) => format!("[{}]", t.elems.iter().map(|e| ts(e, used)).collect::<Vec<_>>().join(", ")),
            Type::Path(p) => {
                let seg = p.path.segments.last().expect("a type path");
                let name = seg.ident.to_string();
                let args = type_args(seg);
                match name.as_str() {
                    "String" | "str" => "string".to_string(),
                    "bool" => "boolean".to_string(),
                    "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" | "f32" | "f64" => "number".to_string(),
                    "Value" => "unknown".to_string(),
                    "Option" => format!("{} | null", ts(args[0], used)),
                    "Vec" | "HashSet" | "BTreeSet" => format!("Array<{}>", ts(args[0], used)),
                    "HashMap" | "BTreeMap" => format!("Record<string, {}>", ts(args[1], used)),
                    _ => {
                        used.insert(name.clone());
                        name
                    }
                }
            }
            _ => panic!("the contract generator does not know this kind of type; use a named type"),
        }
    }

    fn is_command(f: &syn::ItemFn) -> bool {
        f.attrs.iter().any(|a| a.path().segments.last().is_some_and(|s| s.ident == "command"))
    }

    fn find_fn(items: &[Item], name: &str) -> Option<syn::ItemFn> {
        for item in items {
            match item {
                Item::Fn(f) if f.sig.ident == name && is_command(f) => return Some(f.clone()),
                Item::Mod(m) => {
                    if let Some((_, inner)) = &m.content {
                        if let Some(f) = find_fn(inner, name) {
                            return Some(f);
                        }
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn module_files(module: &str) -> Vec<PathBuf> {
        let flat = src_dir().join(format!("{module}.rs"));
        let dir = src_dir().join(module);
        let mut files: Vec<PathBuf> = if dir.is_dir() {
            std::fs::read_dir(&dir)
                .unwrap_or_else(|e| panic!("{module}: {e}"))
                .map(|e| e.expect("a directory entry").path())
                .filter(|p| p.extension().is_some_and(|x| x == "rs"))
                .collect()
        } else {
            Vec::new()
        };
        if flat.exists() {
            files.push(flat);
        }
        assert!(!files.is_empty(), "no source for module {module}");
        files.sort();
        files
    }

    fn command(path: &str, used: &mut BTreeSet<String>) -> Command {
        let mut parts: Vec<&str> = path.split("::").collect();
        let name = parts.pop().expect("a command name");
        let module = parts.pop().expect("a module before the command name");
        let files = module_files(module);
        let f = files
            .iter()
            .find_map(|file| {
                let source = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                let syntax = syn::parse_file(&source).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                find_fn(&syntax.items, name)
            })
            .unwrap_or_else(|| panic!("no #[tauri::command] fn {name} in module {module}"));
        let mut args = Vec::new();
        for input in &f.sig.inputs {
            let FnArg::Typed(typed) = input else { continue };
            let Pat::Ident(id) = &*typed.pat else { panic!("{name}: a command argument that is not a plain name") };
            let last = match &*typed.ty {
                Type::Path(p) => p.path.segments.last().map(|s| s.ident.to_string()),
                _ => None,
            };
            if last.is_some_and(|l| NOT_FROM_THE_PAGE.contains(&l.as_str())) {
                continue;
            }
            let optional = matches!(&*typed.ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "Option"));
            args.push((camel(&id.ident.to_string()), ts(&typed.ty, used), optional));
        }
        let result = match &f.sig.output {
            ReturnType::Default => "void".to_string(),
            ReturnType::Type(_, ty) => match &**ty {
                Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == "IpcResult" || s.ident == "Result") => {
                    let first = type_args(p.path.segments.last().unwrap())[0];
                    ts(first, used)
                }
                other => ts(other, used),
            },
        };
        Command { name: name.to_string(), args, result }
    }

    fn events(used: &mut BTreeSet<String>) -> Vec<(String, String, String)> {
        let source = std::fs::read_to_string(src_dir().join("events.rs")).expect("events.rs");
        let syntax = syn::parse_file(&source).expect("events.rs parses");
        let mut out = Vec::new();
        for item in syntax.items {
            let Item::Const(c) = item else { continue };
            let syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(s), .. }) = &*c.expr else { continue };
            let payload = c
                .attrs
                .iter()
                .filter_map(|a| match &a.meta {
                    syn::Meta::NameValue(nv) => match &nv.value {
                        syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(d), .. }) => d.value().trim().strip_prefix("payload:").map(|p| p.trim().to_string()),
                        _ => None,
                    },
                    _ => None,
                })
                .next()
                .unwrap_or_else(|| panic!("{} has no `/// payload: Type` line", c.ident));
            let ty: Type = syn::parse_str(&payload).unwrap_or_else(|e| panic!("{}: {e}", c.ident));
            out.push((c.ident.to_string(), s.value(), ts(&ty, used)));
        }
        out
    }

    fn render() -> String {
        let mut used = BTreeSet::new();
        let commands: Vec<Command> = super::registered_paths().iter().map(|p| command(p, &mut used)).collect();
        let events = events(&mut used);
        let mut out = String::from("// Generated by the contract test in src-tauri/src/command_names.rs. Do not edit.\n");
        for name in &used {
            let _ = writeln!(out, "import type {{ {name} }} from \"./{name}\";");
        }
        out.push_str("\nexport interface Commands {\n");
        for c in &commands {
            let args = if c.args.is_empty() {
                "null".to_string()
            } else {
                let fields: Vec<String> = c.args.iter().map(|(n, t, opt)| format!("{n}{}: {t}", if *opt { "?" } else { "" })).collect();
                format!("{{ {} }}", fields.join("; "))
            };
            let _ = writeln!(out, "  {}: {{ args: {args}; result: {} }};", c.name, c.result);
        }
        out.push_str("}\n\nexport type CommandName = keyof Commands;\n\nexport interface Events {\n");
        for (_, name, payload) in &events {
            let _ = writeln!(out, "  \"{name}\": {payload};");
        }
        out.push_str("}\n\nexport const EVENT = {\n");
        for (konst, name, _) in &events {
            let _ = writeln!(out, "  {konst}: \"{name}\",");
        }
        out.push_str("} as const satisfies Record<string, keyof Events>;\n");
        out
    }

    #[test]
    fn the_typescript_contract_is_generated_from_the_command_signatures_and_event_table() {
        let text = render();
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(GENERATED);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, &text).expect("write commands.ts");
        }
        assert!(text.matches("result:").count() > 100);
    }
}
