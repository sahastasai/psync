//! Fail-closed LLBC value lowering for the actual decoder, not a replay-loop proof.
use serde_json::Value;
use std::{collections::BTreeMap, env, fs};

type Result<T> = std::result::Result<T, String>;

fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| format!("expected unsigned integer: {v}"))
}

fn array(v: &Value) -> Result<&Vec<Value>> {
    v.as_array().ok_or_else(|| format!("expected array: {v}"))
}

fn tag(v: &Value) -> Result<(&str, &Value)> {
    let o = v.as_object().ok_or("expected tagged object")?;
    if o.len() != 1 {
        return Err("expected exactly one tag".into());
    }
    let (k, v) = o.iter().next().unwrap();
    Ok((k, v))
}

fn list(xs: impl IntoIterator<Item = String>) -> String {
    format!("[{}]", xs.into_iter().collect::<Vec<_>>().join(", "))
}

fn place(v: &Value) -> Result<String> {
    let (kind, x) = tag(&v["kind"])?;
    match kind {
        "Local" => Ok(format!("(.local {})", number(x)?)),
        "Projection" => {
            let ("Field", field) = tag(&x[1])? else {
                return Err("unsupported projection".into());
            };
            let variant = if field[0].is_null() {
                "none".into()
            } else {
                format!("(some {})", number(&field[0])?)
            };
            Ok(format!(
                "(.field {} {variant} {})",
                place(&x[0])?,
                number(&field[1])?
            ))
        }
        _ => Err(format!("unsupported place: {kind}")),
    }
}

fn operand(v: &Value) -> Result<String> {
    let (kind, x) = tag(v)?;
    match kind {
        "Copy" => Ok(format!("(.copy {})", place(&x[0])?)),
        "Move" => Ok(format!("(.move {})", number(&x["kind"]["Local"])?)),
        _ => Err(format!("unsupported operand: {kind}")),
    }
}

fn expression(v: &Value, types: &BTreeMap<u64, String>) -> Result<String> {
    let (kind, x) = tag(v)?;
    match kind {
        "Use" if x[1] == "Yes" => Ok(format!("(.use {})", operand(&x[0])?)),
        "Aggregate" => {
            let ("Adt", a) = tag(&x[0])? else {
                return Err("unsupported aggregate".into());
            };
            if !a[2].is_null() {
                return Err("union aggregate".into());
            }
            let name = if a[0]["builtin"] == "Tuple" {
                "Tuple"
            } else {
                types
                    .get(&number(&a[0]["id"])?)
                    .ok_or("unmodelled aggregate type")?
            };
            let variant = if a[1].is_null() { 0 } else { number(&a[1])? };
            let args = array(&x[1])?
                .iter()
                .map(operand)
                .collect::<Result<Vec<_>>>()?;
            Ok(format!("(.aggregate {name:?} {variant} {})", list(args)))
        }
        _ => Err(format!("unsupported expression: {kind}")),
    }
}

fn block(v: &Value, types: &BTreeMap<u64, String>) -> Result<String> {
    let mut out = Vec::new();
    for s in array(&v["statements"])? {
        let k = &s["kind"];
        if k == "Return" {
            out.push(".ret".into());
            continue;
        }
        let (kind, x) = tag(k)?;
        out.push(match kind {
            "StorageLive" | "StorageDead" => format!("(.clear {})", number(x)?),
            "Assign" => format!(
                "(.assign {} {})",
                number(&x[0]["kind"]["Local"])?,
                expression(&x[1], types)?
            ),
            "Switch" => {
                let data = &x["data"];
                if !data["fallback"].is_null() {
                    return Err("switch fallback unsupported".into());
                }
                let ("Discriminant", p) = tag(&data["scrutinee"])? else {
                    return Err("non-enum switch".into());
                };
                let mut branches = Vec::new();
                for b in array(&data["branches"])? {
                    // Only inline discriminant constants are admitted, not an assumed default.
                    let c = &b[0]["Value"][1]["kind"]["Discriminant"];
                    let variant = number(&c[1])?;
                    let index = usize::try_from(number(&b[1])?).map_err(|_| "branch index")?;
                    let body = array(&x["branches"])?
                        .get(index)
                        .ok_or("branch index out of bounds")?;
                    if branches.iter().any(|(n, _)| *n == variant) {
                        return Err("duplicate variant".into());
                    }
                    branches.push((variant, block(body, types)?));
                }
                format!(
                    "(.switch {} {})",
                    place(p)?,
                    list(branches.into_iter().map(|(n, b)| format!("({n}, {b})")))
                )
            }
            _ => return Err(format!("unsupported statement: {kind}")),
        });
    }
    Ok(list(out))
}

fn lower(d: &Value) -> Result<String> {
    if d["charon_version"] != "0.1.341" || d["has_errors"] != false {
        return Err("expected error-free Charon 0.1.341".into());
    }
    let t = &d["translated"];
    let mut types = BTreeMap::new();
    for ty in array(&t["type_decls"])? {
        if ty.is_null() {
            continue;
        }
        let id = number(&ty["def_id"])?;
        // Declaration structure, rather than version-specific numeric type ids.
        if let Some(vs) = ty["kind"]["Enum"].as_array() {
            let names: Vec<_> = vs
                .iter()
                .map(|v| v["name"].as_str().unwrap_or(""))
                .collect();
            if names == ["None", "Some"] {
                types.insert(id, "Option".into());
            }
            if names == ["Ok", "Err"] {
                types.insert(id, "Result".into());
            }
        } else if ty["kind"]["Struct"]
            .as_array()
            .is_some_and(|f| f.len() == 1)
            && ty["item_meta"]["source_text"]
                .as_str()
                .is_some_and(|s| s.starts_with("pub struct ResultResidual<"))
        {
            types.insert(id, "ResultResidual".into());
        }
    }
    let fs = array(&t["fun_decls"])?;
    let candidates: Vec<_> = fs
        .iter()
        .filter(|f| {
            f["item_meta"]["source_text"]
                .as_str()
                .is_some_and(|s| s.starts_with("pub fn enc("))
        })
        .collect();
    if candidates.len() != 1 {
        return Err("expected unique enc source declaration".into());
    }
    let f = candidates[0];
    if f["item_meta"]["has_errors"] != false
        || f["is_local"] != true && f["item_meta"]["is_local"] != true
    {
        return Err("nonlocal or erroneous decoder".into());
    }
    let b = &f["body"]["Structured"];
    if b["locals"]["arg_count"] != 1 {
        return Err("expected one decoder argument".into());
    }
    let body = block(&b["body"], &types)?;
    Ok(format!(
        "import Decoder1737\nnamespace CharonDecoder1737\nopen Decoder1737\ndef body : List Stmt := {body}\n\ntheorem enc_ok (v : Nat) : run body (inputOk v) = some (outputOk v) := by rfl\ntheorem enc_err (e : Nat) : run body (inputErr e) = some (outputErr e) := by rfl\nend CharonDecoder1737\n#print axioms CharonDecoder1737.enc_ok\n#print axioms CharonDecoder1737.enc_err\n"
    ))
}

fn main() {
    let result = (|| {
        let args: Vec<_> = env::args_os().collect();
        if args.len() != 2 {
            return Err("usage: decoder-value1737 LLBC".into());
        }
        let d: Value = serde_json::from_slice(&fs::read(&args[1]).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        lower(&d)
    })();
    match result {
        Ok(lean) => print!("{lean}"),
        Err(e) => {
            eprintln!("decoder-value1737: unsupported: {e}");
            std::process::exit(1)
        }
    }
}
