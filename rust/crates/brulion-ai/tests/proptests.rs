//! Property tests of the parsers: a stream read in any pieces is the same stream, an answer of
//! any bytes is read without a panic, a GGUF header of any bytes — and of a good one with a byte
//! changed — is refused with a reason or read, never a crash or a large allocation.

mod common;

use brulion_ai::ai::{Request, Response, Settings, StreamReader, read_reply, read_stream};
use brulion_ai::gguf::read_gguf;
use brulion_ai::localfmt::{Piece, prompt, reply, shorten};
use common::gguf_writer::Gguf;
use proptest::prelude::*;
use std::io::Cursor;

const ANTHROPIC: &str = concat!(
    "event: message_start\r\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":7}}}\r\n\r\n",
    ": ping\n",
    "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Żółw \"}}\n\n",
    "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"pływa.\"}}\n\n",
    "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t\",\"name\":\"n\",\"input\":{}}}\n\n",
    "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"a\\\":\"}}\n\n",
    "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"1}\"}}\n\n",
    "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
    "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":5}}\n\n",
);

const OPENAI: &str = concat!(
    "data: {\"model\":\"q\",\"choices\":[{\"index\":0,\"delta\":{\"reasoning_content\":\"Hm\"}}]}\n\n",
    "data: {\"model\":\"q\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Cześć \"}}]}\r\n\r\n",
    "data: {\"model\":\"q\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"świecie\"}}]}\r\r",
    "data: {\"model\":\"q\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"c\",\"function\":{\"name\":\"f\",\"arguments\":\"{}\"}}]},\"finish_reason\":\"tool_calls\"}]}\n\n",
    "data: [DONE]\n\n",
);

fn read_in_pieces(provider: &str, text: &[u8], cuts: &[usize]) -> (String, String, String) {
    let mut reader = StreamReader::new(provider);
    let mut points: Vec<usize> = cuts.iter().map(|c| c % (text.len() + 1)).collect();
    points.sort_unstable();
    let mut from = 0;
    for to in points {
        reader.feed(&text[from..to]);
        from = to;
    }
    reader.feed(&text[from..]);
    reader.feed(b"\n\n");
    (
        reader.partial().text.clone(),
        reader.partial().thoughts.clone(),
        String::from_utf8(
            brulion_qtjson::to_json(
                &brulion_qtjson::Value::Object(reader.message()),
                brulion_qtjson::JsonFormat::Compact,
            )
            .into_bytes(),
        )
        .unwrap(),
    )
}

proptest! {
    #[test]
    fn a_stream_read_in_any_pieces_is_the_same(
        cuts in proptest::collection::vec(0usize..2000, 0..12),
    ) {
        for (provider, text) in [("anthropic", ANTHROPIC), ("openai", OPENAI)] {
            let whole = read_in_pieces(provider, text.as_bytes(), &[]);
            prop_assert_eq!(&read_in_pieces(provider, text.as_bytes(), &cuts), &whole);
        }
    }

    #[test]
    fn an_answer_of_any_bytes_is_read_without_a_panic(
        body in proptest::collection::vec(any::<u8>(), 0..400),
        status in prop_oneof![Just(0u16), Just(200), Just(401), Just(500), 100u16..600],
    ) {
        let response = Response::new(status, body);
        for provider in ["anthropic", "openai"] {
            let settings = Settings { provider: provider.into(), ..Settings::default() };
            let _ = read_reply(&settings, &response);
            let _ = read_stream(&settings, &response);
        }
    }

    #[test]
    fn a_stream_of_any_bytes_is_read_without_a_panic(
        body in proptest::collection::vec(any::<u8>(), 0..400),
    ) {
        for provider in ["anthropic", "openai"] {
            let mut reader = StreamReader::new(provider);
            reader.feed(&body);
            reader.feed(b"\n\n");
            let _ = reader.message();
        }
    }

    #[test]
    fn a_header_of_any_bytes_is_refused_or_read(
        bytes in proptest::collection::vec(any::<u8>(), 0..300),
    ) {
        let info = read_gguf(&mut Cursor::new(bytes.clone()), bytes.len() as i64);
        prop_assert!(info.ok || !info.error.is_empty());
    }

    #[test]
    fn a_good_header_with_a_byte_changed_is_refused_or_read(
        at in 0usize..400,
        value in any::<u8>(),
        cut in 0usize..400,
    ) {
        let mut g = Gguf::new();
        g.text("general.architecture", "qwen3");
        g.u32("qwen3.block_count", 4);
        g.strings("tokenizer.ggml.tokens", &["a", "<|im_start|>", "<|im_end|>"]);
        g.i32s("qwen3.attention.head_count_kv", &[8, 8, 8, 8]);
        g.tensor("token_embd.weight", &[16, 16], 2, 0);
        let mut bytes = g.bytes_of(64);
        let len = bytes.len();
        bytes[at % len] = value;
        bytes.truncate(len - cut % 30);
        let info = read_gguf(&mut Cursor::new(bytes.clone()), bytes.len() as i64);
        prop_assert!(info.ok || !info.error.is_empty());
    }

    #[test]
    fn what_a_model_wrote_is_read_without_a_panic(
        pieces in proptest::collection::vec(
            (prop_oneof![
                Just("<tool_call>"), Just("</tool_call>"), Just("<function="), Just("</function>"),
                Just("<parameter="), Just("</parameter>"), Just("<think>"), Just("</think>"),
            ], any::<bool>(), "[a-z>{}\":\n ]{0,12}"),
            0..24,
        ),
        complete in any::<bool>(),
        thinking in any::<bool>(),
    ) {
        let generated: Vec<Piece> = pieces
            .iter()
            .flat_map(|(tag, special, text)| {
                let mut out = vec![Piece::text(text)];
                if *special {
                    out.push(Piece::special(tag));
                } else {
                    out.push(Piece::text(tag));
                }
                out
            })
            .collect();
        let mut request = Request { effort: if thinking { String::new() } else { "low".into() }, ..Request::default() };
        request.messages.push(brulion_ai::ai::text_message("user", "x"));
        for format in ["lfm3", "chatml", "chatml+think", "llama3", "deepseek3+think", "gemma"] {
            let answer = reply(format, &generated, &request, complete);
            // What the model wrote goes back into a request the format writes.
            let mut next = request.clone();
            let mut turn = brulion_ai::ai::text_message("assistant", "");
            turn.raw = answer.raw.clone();
            next.messages.push(turn);
            next.messages.push(brulion_ai::ai::text_message("user", "dalej"));
            let _ = prompt(format, &next);
        }
    }

    #[test]
    fn shortening_keeps_what_it_may_not_cut(
        lengths in proptest::collection::vec(0usize..3000, 1..5),
        chars in 1i32..6000,
    ) {
        let mut request = Request { system: "system".into(), ..Request::default() };
        for (i, n) in lengths.iter().enumerate() {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            request.messages.push(brulion_ai::ai::text_message(role, &"ż".repeat(*n)));
        }
        let before: Vec<usize> = request.messages.iter().map(|m| m.content.chars().count()).collect();
        let removed = shorten(&mut request, chars);
        prop_assert!(removed >= 0);
        prop_assert_eq!(request.system.as_str(), "system");
        for (m, was) in request.messages.iter().zip(before) {
            prop_assert!(m.content.chars().count() <= was.max(1000));
        }
    }
}
