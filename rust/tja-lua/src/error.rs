//! `LogNotification.PopError` equivalent: errors are collected, the host drains and shows them.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub script: String,
    pub message: String,
}

/// The arguments of a failed call for its error text: short values as they are (CLuaScript.DescribeArg).
pub fn describe_args(args: &mlua::MultiValue) -> String {
    args.iter()
        .map(|v| match v {
            mlua::Value::Nil => "null".to_string(),
            mlua::Value::Boolean(b) => b.to_string(),
            mlua::Value::Integer(i) => i.to_string(),
            mlua::Value::Number(n) => n.to_string(),
            mlua::Value::String(s) => {
                let s = s.to_string_lossy();
                if s.chars().count() <= 64 {
                    format!("\"{s}\"")
                } else {
                    format!("\"{}...\"", s.chars().take(64).collect::<String>())
                }
            }
            other => other.type_name().to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}
