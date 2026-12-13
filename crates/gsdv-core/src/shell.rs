/// 把一个参数转成 POSIX shell 单词：只含安全字符时原样返回，否则加单引号。
///
/// 适用场景：拼 hook 脚本、`sh -c` 命令和展示用的命令行。
/// 例：`/w/a` -> `/w/a`；`/w/a b` -> `'/w/a b'`；`it's` -> `'it'\''s'`；`` -> `''`。
pub fn shell_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    // 这些字符在单词中间不会被 shell 解释。
    if value.bytes().all(|byte| {
        byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'_' | b'-' | b'.' | b'/' | b':' | b'=' | b'@' | b'+' | b'%'
            )
    }) {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}
