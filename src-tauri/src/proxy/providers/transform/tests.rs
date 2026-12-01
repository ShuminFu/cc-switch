use super::*;

fn run_tool_choice(value: Value) -> Value {
    let input = json!({
        "model": "gpt-4o",
        "messages": [{"role": "user", "content": "Hello"}],
        "tools": [{
            "name": "search",
            "description": "search the web",
            "input_schema": {"type": "object", "properties": {}}
        }],
        "tool_choice": value,
    });
    anthropic_to_openai(input).unwrap()["tool_choice"].clone()
}

mod reasoning;
mod request;
mod response;
