use serde_json::{Value, json};
use std::io::{BufRead, Write};
pub fn reply(
    req: &Value,
    server: &str,
    version: &str,
    definitions: Value,
    call: impl FnOnce(&str, &Value) -> Result<Value, String>,
) -> Option<Value> {
    let id = req.get("id")?;
    let params = &req["params"];
    let result = match req["method"].as_str()? {
        "initialize" => {
            let v = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-06-18");
            json!({"protocolVersion":v,"capabilities":{"tools":{}},"serverInfo":{"name":server,"version":version}})
        }
        "ping" => json!({}),
        "tools/list" => definitions,
        "tools/call" => {
            let res = call(params["name"].as_str().unwrap_or(""), &params["arguments"]);
            let err = res.is_err();
            let text = res.map(|x| x.to_string()).unwrap_or_else(|e| e);
            json!({"content":[{"type":"text","text":text}],"isError":err})
        }
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            );
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
pub fn serve(reply: impl Fn(&Value) -> Option<Value>) {
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let response = match serde_json::from_str(&line) {
            Ok(v) => reply(&v),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(v) = response
            && writeln!(out, "{v}").and_then(|_| out.flush()).is_err()
        {
            break;
        }
    }
}

use super::*;
use std::cell::RefCell;
const OBJECT: &str = "/io/github/exo273/HelionCore";
const INTERFACE: &str = "io.github.exo273.HelionCore";
type Handler = Box<dyn Fn(&str, &Value) -> Res<Value>>;
thread_local! {
 static WINDOWS:RefCell<std::collections::BTreeMap<String,Handler>>=RefCell::new(Default::default());
 static READY:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};
}
fn dispatch(method: &str, args: &Value) -> Res<Value> {
    WINDOWS.with_borrow(|all| {
        if method == "list" {
            return Ok(Value::Array(
                all.iter()
                    .filter_map(|(id, f)| {
                        f("title", args)
                            .ok()
                            .map(|title| json!({"id":id,"title": title}))
                    })
                    .collect(),
            ));
        }
        let id = args["id"].as_str().ok_or("Falta el identificador")?;
        all.get(id).ok_or("Documento cerrado o sin permiso")?(method, args)
    })
}
pub(crate) fn register(win: &gtk::ApplicationWindow, handler: Handler) -> Res<()> {
    if !READY.get() {
        let connection = win
            .application()
            .and_then(|a| a.dbus_connection())
            .ok_or("D-Bus no disponible")?;
        let node=gio::DBusNodeInfo::for_xml(r#"<node><interface name="io.github.exo273.HelionCore"><method name="Call"><arg type="s" direction="in"/><arg type="s" direction="in"/><arg type="s" direction="out"/></method></interface></node>"#).map_err(|e|e.to_string())?;
        connection
            .register_object(OBJECT, &node.lookup_interface(INTERFACE).unwrap())
            .method_call(|_, _, _, _, _, params, inv| {
                let res = params
                    .get::<(String, String)>()
                    .and_then(|(m, a)| serde_json::from_str(&a).ok().map(|v| dispatch(&m, &v)))
                    .unwrap_or_else(|| Err("Solicitud inválida".into()));
                inv.return_value(Some(&(serde_json::to_string(&res).unwrap(),).to_variant()))
            })
            .build()
            .map_err(|e| e.to_string())?;
        READY.set(true);
    }
    let id = glib::uuid_string_random().to_string();
    WINDOWS.with_borrow_mut(|all| all.insert(id.clone(), handler));
    win.connect_destroy(move |_| {
        WINDOWS.with_borrow_mut(|all| all.remove(&id));
    });
    Ok(())
}
fn definitions(app: &str) -> Value {
    let mut tools = vec![];
    for (verb, description) in [
        ("list", "Enumera ventanas con permiso MCP"),
        (
            "read",
            "Lee el texto compartido por bloques de 16000 caracteres",
        ),
        (
            "suggest",
            "Propone texto para insertar. Requiere aprobación en la ventana",
        ),
    ] {
        let mut properties = json!({});
        let mut required = vec![];
        if verb != "list" {
            properties["id"] = json!({"type":"string"});
            required.push("id");
        }
        if verb == "read" {
            properties["offset"] = json!({"type":"integer","minimum":0})
        }
        if verb == "suggest" {
            properties["text"] = json!({"type":"string","maxLength":16000});
            required.push("text");
        }
        tools.push(json!({"name":format!("helion_{app}_{verb}"),"description":description,"inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},"annotations":{"readOnlyHint":verb!="suggest"}}));
    }
    json!({"tools": tools})
}
pub fn desktop(app: &str, bus: &str, version: &str) {
    let name = format!("helion-{app}");
    serve(|req| {
        reply(req, &name, version, definitions(app), |tool, args| {
            let verb = tool
                .strip_prefix(&format!("helion_{app}_"))
                .filter(|s| matches!(*s, "list" | "read" | "suggest"))
                .ok_or("Herramienta desconocida")?;
            let conn = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
                .map_err(|e| e.to_string())?;
            let v = conn
                .call_sync(
                    Some(bus),
                    OBJECT,
                    INTERFACE,
                    "Call",
                    Some(&(verb, args.to_string()).to_variant()),
                    None,
                    gio::DBusCallFlags::NO_AUTO_START,
                    5000,
                    gio::Cancellable::NONE,
                )
                .map_err(|_| format!("Abre Helion {app} y habilita MCP en el panel lateral."))?;
            let (data,) = v.get::<(String,)>().ok_or("Respuesta no válida")?;
            serde_json::from_str::<Res<Value>>(&data).map_err(|e| e.to_string())?
        })
    })
}
#[test]
fn permission_and_protocol() {
    assert_eq!(dispatch("list", &json!({})), Ok(json!([])));
    assert!(dispatch("read", &json!({"id":"closed"})).is_err());
    assert!(
        reply(
            &json!({"method":"notifications/initialized"}),
            "test",
            "1",
            json!({}),
            |_, _| unreachable!()
        )
        .is_none()
    );
    assert_eq!(
        definitions("slides")["tools"][2]["name"],
        "helion_slides_suggest"
    );
}
