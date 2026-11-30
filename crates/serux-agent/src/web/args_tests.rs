//! Input checks and tool definitions of `web_search` and `web_fetch`
//! (DESIGN.md 4.9.14, AC-119). Test names start with `web_tools_`.

use serde_json::{json, Value};

use super::args::{parse, FetchArgs, SearchArgs, WebCall};
use super::schema::{web_anthropic_tools, web_openai_tools, web_tool_defs};
use crate::tools::{tool_defs, ArgError};

fn search(input: Value) -> Result<SearchArgs, ArgError> {
    match parse("web_search", &input)? {
        WebCall::Search(a) => Ok(a),
        other => panic!("not a search: {other:?}"),
    }
}

fn fetch(input: Value) -> Result<FetchArgs, ArgError> {
    match parse("web_fetch", &input)? {
        WebCall::Fetch(a) => Ok(a),
        other => panic!("not a fetch: {other:?}"),
    }
}

// --- web_search ----------------------------------------------------------------

#[test]
fn web_tools_a_search_with_only_a_query_gets_the_defaults() {
    let got = search(json!({"query": "dtc overlay"})).unwrap();

    assert_eq!(got.query, "dtc overlay");
    assert_eq!(got.count, 5);
    assert_eq!(got.recency, None);
    assert_eq!(got.lang, None);
}

#[test]
fn web_tools_blank_optional_fields_are_not_given() {
    // Models that fill every field send "" or null for what they do not need.
    let got = search(json!({"query": "q", "count": null, "recency": "", "lang": " "})).unwrap();
    assert_eq!((got.count, got.recency, got.lang), (5, None, None));
    assert_eq!(
        fetch(json!({"url": "https://x.test/", "start": null}))
            .unwrap()
            .start,
        0
    );
    // A blank query or address is still refused, and so is an unknown field.
    assert!(search(json!({"query": ""})).is_err());
    assert!(fetch(json!({"url": ""})).is_err());
    assert!(search(json!({"query": "q", "nonce": ""})).is_err());
    // A value that is given but wrong is still refused.
    assert!(search(json!({"query": "q", "recency": "decade"})).is_err());
}

#[test]
fn web_tools_every_search_field_is_read() {
    let got = search(json!({"query": "q", "count": 10, "recency": "week", "lang": "zh"})).unwrap();

    assert_eq!(got.count, 10);
    assert_eq!(got.recency, Some(serux_web::Recency::Week));
    assert_eq!(got.lang, Some(serux_web::Lang::Zh));
}

#[test]
fn web_tools_each_recency_and_language_value_is_accepted() {
    for (text, want) in [
        ("day", serux_web::Recency::Day),
        ("week", serux_web::Recency::Week),
        ("month", serux_web::Recency::Month),
        ("year", serux_web::Recency::Year),
    ] {
        assert_eq!(
            search(json!({"query": "q", "recency": text}))
                .unwrap()
                .recency,
            Some(want)
        );
    }
    assert_eq!(
        search(json!({"query": "q", "lang": "en"})).unwrap().lang,
        Some(serux_web::Lang::En)
    );
}

#[test]
fn web_tools_the_query_length_is_counted_in_characters_and_its_edges_are_exact() {
    assert!(search(json!({"query": "a"})).is_ok());
    assert!(search(json!({"query": "a".repeat(128)})).is_ok());
    assert!(
        search(json!({"query": "\u{4e2d}".repeat(128)})).is_ok(),
        "128 characters, 384 bytes"
    );
    assert!(search(json!({"query": "a".repeat(129)})).is_err());
}

#[test]
fn web_tools_an_empty_or_blank_query_is_refused() {
    for q in ["", "   ", "\n\t"] {
        assert!(search(json!({"query": q})).is_err(), "{q:?}");
    }
}

#[test]
fn web_tools_a_query_with_control_characters_is_refused() {
    assert!(search(json!({"query": "a\u{0}b"})).is_err());
    assert!(search(json!({"query": "a\u{1b}[31mb"})).is_err());
}

#[test]
fn web_tools_count_outside_one_to_ten_or_not_a_whole_number_is_refused() {
    for count in [json!(0), json!(11), json!(-1), json!(2.5), json!("5")] {
        assert!(
            search(json!({"query": "q", "count": count})).is_err(),
            "{count}"
        );
    }
    assert!(search(json!({"query": "q", "count": 1})).is_ok());
}

#[test]
fn web_tools_an_unknown_recency_or_language_is_refused() {
    assert!(search(json!({"query": "q", "recency": "hour"})).is_err());
    assert!(
        search(json!({"query": "q", "recency": "Week"})).is_err(),
        "the enum is exact"
    );
    assert!(search(json!({"query": "q", "lang": "fr"})).is_err());
    assert!(search(json!({"query": "q", "lang": 1})).is_err());
}

#[test]
fn web_tools_a_search_without_a_query_or_with_another_field_is_refused() {
    assert!(search(json!({})).is_err());
    assert!(search(json!({"q": "x"})).is_err());
    assert!(
        search(json!({"query": "q", "provider": "brave"})).is_err(),
        "the model cannot pick the service"
    );
    assert!(search(json!({"query": 5})).is_err());
}

// --- web_fetch ---------------------------------------------------------------

#[test]
fn web_tools_a_fetch_reads_its_address_and_starts_at_zero_by_default() {
    let got = fetch(json!({"url": "https://docs.example.test/a"})).unwrap();

    assert_eq!(got.url, "https://docs.example.test/a");
    assert_eq!(got.start, 0);
}

#[test]
fn web_tools_a_fetch_can_start_further_on() {
    assert_eq!(
        fetch(json!({"url": "https://x.test/", "start": 12000}))
            .unwrap()
            .start,
        12000
    );
    assert_eq!(
        fetch(json!({"url": "https://x.test/", "start": 0}))
            .unwrap()
            .start,
        0
    );
}

#[test]
fn web_tools_a_negative_or_fractional_start_is_refused() {
    for start in [json!(-1), json!(1.5), json!("10")] {
        assert!(
            fetch(json!({"url": "https://x.test/", "start": start})).is_err(),
            "{start}"
        );
    }
}

#[test]
fn web_tools_the_address_length_limit_is_exact() {
    let at_limit = format!(
        "https://x.test/{}",
        "a".repeat(2048 - "https://x.test/".len())
    );
    assert_eq!(at_limit.chars().count(), 2048);

    assert!(fetch(json!({ "url": at_limit })).is_ok());
    assert!(fetch(json!({ "url": format!("{at_limit}a") })).is_err());
}

#[test]
fn web_tools_a_fetch_without_an_address_or_with_another_field_is_refused() {
    assert!(fetch(json!({})).is_err());
    assert!(fetch(json!({"url": ""})).is_err());
    assert!(fetch(json!({"url": "https://x.test/", "method": "POST"})).is_err());
    assert!(fetch(json!({"url": ["https://x.test/"]})).is_err());
}

#[test]
fn web_tools_the_address_is_kept_as_given_for_the_gate_to_judge() {
    // Scheme, user name and private hosts are WebGate's business (it gives
    // `Invalid` and `Private`); this check only takes the text.
    for url in ["ftp://x.test/", "http://10.0.0.1/", "https://u:p@x.test/"] {
        assert_eq!(fetch(json!({ "url": url })).unwrap().url, url);
    }
}

#[test]
fn web_tools_a_refusal_names_the_field_and_never_echoes_what_the_model_sent() {
    let secret = "S3cr3t-Canary-9f3a";
    let e = search(json!({"query": "q", "count": secret})).unwrap_err();

    assert!(e.0.contains("count"), "{}", e.0);
    assert!(!e.0.contains(secret), "{}", e.0);
    let e = search(json!({ "query": "q", secret: 1 })).unwrap_err();
    assert!(
        !e.0.contains(secret),
        "a field name the model made up is cut: {}",
        e.0
    );
}

#[test]
fn web_tools_an_input_that_is_not_an_object_or_a_tool_that_does_not_exist_is_refused() {
    assert!(parse("web_search", &json!("q")).is_err());
    assert!(parse("web_fetch", &json!(null)).is_err());
    assert!(parse("deepseek_web_search", &json!({"query": "q"})).is_err());
    assert!(parse("web_search_20260209", &json!({"query": "q"})).is_err());
}

// --- definitions (AC-119) ---------------------------------------------------------

fn names(tools: &Value) -> Vec<String> {
    tools
        .as_array()
        .expect("an array")
        .iter()
        .map(|t| {
            let name = t.get("name").or_else(|| t["function"].get("name"));
            name.and_then(Value::as_str).unwrap_or_default().to_owned()
        })
        .collect()
}

#[test]
fn web_tools_both_protocols_get_exactly_the_two_client_tools() {
    assert_eq!(names(&web_anthropic_tools()), ["web_search", "web_fetch"]);
    assert_eq!(names(&web_openai_tools()), ["web_search", "web_fetch"]);
}

#[test]
fn web_tools_no_definition_has_a_type_a_server_would_run() {
    // RL-28: no vendor-hosted search or fetch. A client tool has no `type` on the
    // Anthropic side, and `"type": "function"` on the OpenAI side.
    for tool in web_anthropic_tools().as_array().unwrap() {
        assert!(tool.get("type").is_none(), "{tool}");
    }
    for tool in web_openai_tools().as_array().unwrap() {
        assert_eq!(tool["type"], "function", "{tool}");
    }
    let all = format!("{}{}", web_anthropic_tools(), web_openai_tools());
    for banned in [
        "web_search_2",
        "web_fetch_2",
        "deepseek_",
        "web_search_preview",
    ] {
        assert!(!all.contains(banned), "{banned}");
    }
}

#[test]
fn web_tools_the_anthropic_form_is_strict_and_the_openai_form_is_not() {
    for tool in web_anthropic_tools().as_array().unwrap() {
        assert_eq!(tool["strict"], true, "{tool}");
    }
    for tool in web_openai_tools().as_array().unwrap() {
        assert!(
            tool.get("strict").is_none() && tool["function"].get("strict").is_none(),
            "{tool}"
        );
    }
}

/// Every object schema inside `v`, at any depth.
fn objects(v: &Value, out: &mut Vec<Value>) {
    if let Some(map) = v.as_object() {
        if map.get("type") == Some(&json!("object")) {
            out.push(v.clone());
        }
        for child in map.values() {
            objects(child, out);
        }
    }
}

#[test]
fn web_tools_the_schemas_use_only_what_strict_tool_use_accepts() {
    // No numeric or string bounds; every object closed; required present.
    for def in web_tool_defs() {
        let text = def.input_schema.to_string();
        for banned in [
            "minimum",
            "maximum",
            "minLength",
            "maxLength",
            "multipleOf",
            "pattern",
        ] {
            assert!(
                !text.contains(&format!("\"{banned}\"")),
                "{}: {banned}",
                def.name
            );
        }
        let mut found = Vec::new();
        objects(&def.input_schema, &mut found);
        assert!(!found.is_empty());
        for obj in found {
            assert_eq!(obj["additionalProperties"], false, "{}: {obj}", def.name);
            assert!(obj["required"].is_array(), "{}: {obj}", def.name);
        }
    }
}

#[test]
fn web_tools_the_ranges_that_are_checked_locally_are_stated_in_the_descriptions() {
    let defs = web_tool_defs();
    let search = defs[0].input_schema.to_string();
    let fetch = defs[1].input_schema.to_string();

    assert!(
        search.contains("128") && search.contains("1 to 10"),
        "{search}"
    );
    assert!(fetch.contains("2048"), "{fetch}");
}

#[test]
fn web_tools_the_descriptions_say_the_text_is_untrusted() {
    for def in web_tool_defs() {
        assert!(def.description.contains("untrusted"), "{}", def.name);
    }
}

#[test]
fn web_tools_the_definitions_are_the_same_bytes_every_time() {
    // The tool list is part of the cached prefix (DESIGN.md 4.9.14).
    assert_eq!(
        web_anthropic_tools().to_string(),
        web_anthropic_tools().to_string()
    );
    assert_eq!(
        web_openai_tools().to_string(),
        web_openai_tools().to_string()
    );
}

#[test]
fn web_tools_the_web_tools_do_not_collide_with_the_read_tools() {
    let read: Vec<&str> = tool_defs().iter().map(|d| d.name).collect();
    for def in web_tool_defs() {
        assert!(!read.contains(&def.name), "{}", def.name);
    }
}
