//! One import-free core Wasm module for a persistent UI and a stateless tool.

use serde_json::{Value, json};
use std::sync::Mutex;

static INPUT: Mutex<[u8; 16384]> = Mutex::new([0; 16384]);
static OUTPUT: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static COUNT: Mutex<u32> = Mutex::new(0);

#[unsafe(no_mangle)]
pub extern "C" fn hexu_input_v1() -> *mut u8 {
    INPUT.lock().unwrap().as_mut_ptr()
}

// The host writes only between calls. The output stays live until the next evaluation.
#[unsafe(no_mangle)]
pub extern "C" fn hexu_eval_v1(len: usize) -> u64 {
    let input = INPUT.lock().unwrap();
    let reply = match input
        .get(..len)
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
    {
        Some(request) if request.get("method").is_some() => tool(&request),
        Some(request) if request.is_object() => screen(&request["event"]),
        _ => json!({"error": "Invalid request"}),
    };
    let mut output = OUTPUT.lock().unwrap();
    output.clear();
    serde_json::to_writer(&mut *output, &reply).unwrap();
    ((output.as_ptr() as u64) << 32) | output.len() as u64
}

fn tool(request: &Value) -> Value {
    if request["method"] == "hexu.manifest" {
        // Embed the package schema at build time. Discovery needs no filesystem import.
        let package: Value =
            serde_json::from_slice(include_bytes!("../paseo-plugin.json")).unwrap();
        return json!({"output": {
            "methods": ["counter.add"],
            "tools": [{
                "name": "counter_add",
                "description": "Add counts.",
                "method": "counter.add",
                "inputSchema": package["managerActions"]["counter.add"]["input"]
            }]
        }});
    }
    if request["method"] != "counter.add" {
        return json!({"error": "Unknown method"});
    }
    let input = &request["input"];
    let number = |key: &str| u32::try_from(input[key].as_u64()?).ok();
    match (
        input.as_object().map(|obj| obj.len()),
        number("count"),
        number("by"),
    ) {
        (Some(2), Some(count), Some(by)) => match count.checked_add(by) {
            Some(sum) => json!({"output": {"count": sum}}),
            None => json!({"error": "Counter overflow"}),
        },
        _ => json!({"error": "Expected unsigned 32-bit count and by"}),
    }
}

fn screen(event: &Value) -> Value {
    let mut count = COUNT.lock().unwrap();
    if event["kind"] == "press" && event["id"] == "increment" && event["gen"] == *count {
        *count = count.saturating_add(1);
    }
    let n = *count;
    json!({
        "gen": n,
        "screens": [{
            "id": "counter",
            "title": "Counter",
            "tree": {"kind": "vstack", "children": [
                {"kind": "text", "text": format!("Count: {n}")},
                {"kind": "button", "actionId": "increment", "label": "Add one", "disabled": n == u32::MAX}
            ]}
        }]
    })
}
