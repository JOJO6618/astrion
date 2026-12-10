//! Decode only a top-level JSON string; incomplete escapes remain buffered.
use serde_json::Value;

pub(super) fn string_field(input: &str, field: &str) -> Option<(String, bool)> {
    let bytes=input.as_bytes();
    let mut at=0;
    whitespace(bytes,&mut at);
    if bytes.get(at)!=Some(&b'{'){return None;} at+=1;
    loop {
        whitespace(bytes,&mut at);
        let (key,closed,end)=string(input,at)?;
        if !closed{return None;} at=end;
        whitespace(bytes,&mut at);
        if bytes.get(at)!=Some(&b':'){return None;} at+=1;
        whitespace(bytes,&mut at);
        if key==field {
            let (text,closed,_)=string(input,at)?;
            return Some((text,closed));
        }
        // serde handles arrays/objects/nested strings before the requested key.
        let mut decoder=serde_json::Deserializer::from_str(&input[at..]).into_iter::<Value>();
        decoder.next()?.ok()?;
        at+=decoder.byte_offset();
        whitespace(bytes,&mut at);
        if bytes.get(at)!=Some(&b','){return None;} at+=1;
    }
}
fn whitespace(bytes:&[u8],at:&mut usize){while bytes.get(*at).is_some_and(u8::is_ascii_whitespace){*at+=1;}}
fn string(input:&str,start:usize)->Option<(String,bool,usize)> {
    let bytes=input.as_bytes();
    if bytes.get(start)!=Some(&b'"'){return None;}
    let mut at=start+1;
    let mut text=String::new();
    while at<bytes.len() {
        match bytes[at] {
            b'"'=>return Some((text,true,at+1)),
            b'\\'=>{
                let Some(escaped)=bytes.get(at+1) else {break;};
                let mut end=at+2;
                if *escaped==b'u' {
                    end=at+6;
                    if bytes.len()<end{break;}
                    let code=u16::from_str_radix(input.get(at+2..end)?,16).ok()?;
                    if (0xd800..=0xdbff).contains(&code) {
                        end=at+12;
                        if bytes.len()<end{break;}
                    }
                }
                let fragment=serde_json::from_str::<String>(&format!("\"{}\"",input.get(at..end)?)).ok()?;
                text.push_str(&fragment);at=end;
            }
            0..=31=>return None,
            _=>{let character=input[at..].chars().next()?;text.push(character);at+=character.len_utf8();}
        }
    }
    Some((text,false,at))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn top_level_text_keeps_quotes_newlines_and_surrogates() {
        let input=r#"{"nested":{"text":"wrong"},"type":"text","text":"line\nquote\" slash\\ emoji\uD83D\uDE00尾"}"#;
        assert_eq!(string_field(input,"text"),Some(("line\nquote\" slash\\ emoji😀尾".into(),true)));
        let complete="line\nquote\" slash\\ emoji😀尾";
        for (end,_) in input.char_indices().skip(1) {
            if let Some((text,_))=string_field(&input[..end],"text") {assert!(complete.starts_with(&text),"{text:?}");}
        }
    }
    #[test]
    fn unfinished_unicode_does_not_flash_replacement_characters() {
        assert_eq!(string_field(r#"{"text":"a\uD83D\uDE"#,"text"),Some(("a".into(),false)));
        assert_eq!(string_field(r#"{"text":"a\"b"#,"text"),Some(("a\"b".into(),false)));
        assert_eq!(string_field(r#"{"text":"a\\"#,"text"),Some(("a\\".into(),false)));
        assert_eq!(string_field(r#"{"text":"a\"#,"text"),Some(("a".into(),false)));
    }
}
