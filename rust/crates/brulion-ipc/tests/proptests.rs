//! Property tests: nothing a peer sends panics a parser or a server, and what is encoded is read
//! back.

use brulion_ipc::{
    AsyncControlClient, ControlRequest, ControlServer, Value, check_request, encode_message,
    encode_request, parse_message, parse_request,
};
use brulion_qtjson::{Object, Value as Json};
use proptest::prelude::*;

fn text() -> impl Strategy<Value = String> {
    prop::collection::vec(
        prop_oneof![
            any::<char>().prop_filter("no byte order mark", |c| *c != '\u{feff}'),
            prop::sample::select(vec!['"', '\\', '\n', ' ', 'ż', 'a', '{', '}'])
        ],
        0..12,
    )
    .prop_map(|c| c.into_iter().collect())
}

proptest! {
    #[test]
    fn a_request_line_comes_back(id in any::<i32>(), method in "[a-zA-Z]{1,12}", key in text(), value in text()) {
        let mut params = Object::new();
        if !key.is_empty() {
            params.insert(key.as_str(), value.as_str());
        }
        let line = encode_request(&Json::Integer(i64::from(id)), &method, &params);
        prop_assert!(!line.contains(&b'\n'));
        let request = parse_request(&line).unwrap();
        prop_assert_eq!(request.id, Json::Integer(i64::from(id)));
        prop_assert_eq!(request.method, method);
        prop_assert_eq!(request.params, params);
    }

    #[test]
    fn a_message_comes_back(verb in "[a-z-]{1,10}", key in "[a-zA-Z]{1,6}", value in text()) {
        let mut payload = Object::new();
        payload.insert(key.as_str(), value.as_str());
        let line = encode_message(&verb, &payload);
        let message = parse_message(&line).unwrap();
        prop_assert_eq!(message.verb, verb);
        prop_assert_eq!(message.payload, payload);
    }

    #[test]
    fn garbage_is_refused_without_a_panic(data in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = parse_request(&data);
        let _ = parse_message(&data);
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        server.accept(1, 1, 1);
        server.receive(1, &data);
        server.receive(1, b"\n");
        let _ = server.take_actions();
        let mut client = AsyncControlClient::new("/k", "t", "c");
        client.start(0);
        client.connected(1, 1, 0);
        client.received(&data, 0);
        client.received(b"\n", 0);
        let _ = client.take_answers();
    }

    #[test]
    fn every_line_of_json_the_server_reads_is_answered_or_handed_on(
        method in "[a-zA-Z]{1,10}", param in "[a-z]{0,6}", n in -5i32..5, flag in any::<bool>()
    ) {
        let mut server = ControlServer::new();
        server.set_has_handler(true);
        server.accept(1, 1, 1);
        let line = format!("{{\"id\":{n},\"method\":\"{method}\",\"params\":{{\"{param}\":{flag}}}}}\n");
        server.receive(1, line.as_bytes());
        let actions = server.take_actions();
        prop_assert_eq!(actions.len(), 1, "{}", line);
        let request = parse_request(line.as_bytes()).unwrap();
        let refused = check_request(&request).is_some();
        prop_assert_eq!(matches!(actions[0], ServerAction::Write { .. }), refused);
    }
}
