use super::*;

async fn ask(server: &TestServer, question: &str, session: &str) -> Response {
    server.call("POST", "/chat", &[], Some(json!({"message": question, "session": session}))).await
}

/// Lượt duy nhất trong lịch sử, chờ tới khi nó được ghi.
async fn recorded_turn(server: &TestServer, session: &str) -> Value {
    for _ in 0..200 {
        let (status, body) = server.admin("GET", &format!("/admin/chats/{session}"), None).await;
        if status == StatusCode::OK {
            return body["turns"][0].clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("lượt chưa được ghi");
}

#[tokio::test]
async fn every_route_needs_the_backend_token() {
    let server = TestServer::start(&[]).await;
    for (method, path) in [("GET", "/health"), ("POST", "/chat"), ("GET", "/admin/schema"), ("POST", "/admin/login")] {
        let request = Request::builder().method(method).uri(path).body(Body::empty()).unwrap();
        assert_eq!(server.send(request).await.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    let response = server.call("GET", "/health", &[], None).await;
    assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    assert_eq!(json_of(response).await, json!({"status": "ok"}));
}

#[tokio::test]
async fn an_answer_is_streamed_then_recorded() {
    let server = TestServer::start(&[]).await;
    let response = ask(&server, "nghỉ học tạm thời", "").await;
    let session = response.headers()["x-chat-session"].to_str().unwrap().to_owned();
    assert_eq!(response.headers()["cache-control"], "no-cache");
    let answer = "Mục: Thủ tục nghỉ học tạm thời";
    assert_eq!(
        events_of(response).await,
        [
            json!({"type": "lookup_started", "keywords": "nghỉ học tạm thời"}),
            json!({"type": "lookup_finished"}),
            json!({"type": "text_delta", "content": answer}),
            json!({"type": "completed", "content": answer}),
        ]
    );

    // Luồng chỉ khép sau khi ghi xong, nên không phải chờ thêm.
    let (_, body) = server.admin("GET", &format!("/admin/chats/{session}"), None).await;
    let turn = &body["turns"][0];
    assert_eq!((&turn["outcome"], &turn["answer"]), (&json!("ok"), &json!(answer)));
    assert_eq!(turn["lookups"][0]["results"][0], "Thủ tục nghỉ học tạm thời");
    assert_eq!(turn["flags"], json!([]));
}

#[tokio::test]
async fn a_model_failure_becomes_a_sentence_and_the_detail_stays_in_the_history() {
    let server = TestServer::start(&[]).await;
    let session = "20260901T080000-0a1b2c";
    let events = events_of(ask(&server, BROKEN, session).await).await;
    assert_eq!(events.len(), 1);
    assert!(events[0]["type"] == "error" && !events[0]["content"].as_str().unwrap().contains("khoá sai"));
    let turn = recorded_turn(&server, session).await;
    assert_eq!(turn["outcome"], "error");
    assert!(turn["error"].as_str().unwrap().contains("khoá sai"));
}

#[tokio::test]
async fn closing_the_page_frees_the_slot_and_is_recorded() {
    let server = TestServer::start(&["--turn-slots", "1", "--turn-queue", "1"]).await;
    let session = "20260901T080000-0a1b2c";
    let silent = ask(&server, SILENT, session).await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let queued = ask(&server, "học phí", "").await;
    tokio::time::sleep(Duration::from_millis(20)).await;
    let refused = events_of(ask(&server, "bảo lưu", "").await).await;
    assert!(refused[0]["content"].as_str().unwrap().contains("nhiều người hỏi cùng lúc"));

    drop(silent);
    let events = events_of(queued).await;
    assert_eq!(events[0], json!({"type": "queued", "position": 1}));
    assert_eq!(events.last().unwrap()["type"], "completed");
    assert_eq!(recorded_turn(&server, session).await["outcome"], "abandoned");
}

#[tokio::test]
async fn a_flood_is_refused_before_it_costs_anything() {
    let server = TestServer::start(&["--daily-turns", "7"]).await;
    let session = "20260901T080000-0a1b2c";
    let mut statuses = Vec::new();
    for _ in 0..6 {
        statuses.push(ask(&server, "học phí", session).await.status());
    }
    assert_eq!(statuses, [[StatusCode::OK; 5].as_slice(), &[StatusCode::TOO_MANY_REQUESTS]].concat());

    let response = ask(&server, "học phí", session).await;
    assert!(response.headers().contains_key("retry-after"));
    assert!(json_of(response).await["detail"].as_str().unwrap().starts_with("Bạn hỏi hơi nhanh"));

    // Đổi phiên thì hết nhịp phiên, nhưng ngân sách ngày vẫn chặn.
    let statuses = [ask(&server, "a", "").await.status(), ask(&server, "b", "").await.status()];
    assert_eq!(statuses, [StatusCode::OK; 2]);
    let response = ask(&server, "c", "").await;
    assert!(json_of(response).await["detail"].as_str().unwrap().contains("ngày mai"));
}

#[tokio::test]
async fn one_address_cannot_escape_the_limit_by_changing_sessions() {
    let server = TestServer::start(&["--per-ip", "1"]).await;
    let mut allowed = [0, 0];
    for _ in 0..40 {
        for (count, ip) in allowed.iter_mut().zip(["10.0.0.1", "10.0.0.2"]) {
            let body = Some(json!({"message": "x"}));
            let response = server.call("POST", "/chat", &[("x-client-ip", ip)], body).await;
            *count += usize::from(response.status() == StatusCode::OK);
        }
    }
    assert_eq!(allowed, [30, 30]);
}

#[tokio::test]
async fn bad_requests_are_refused_with_a_reason() {
    let server = TestServer::start(&[]).await;
    let long = "a".repeat(4001);
    let huge = "a".repeat(300 * 1024);
    for (body, status) in [
        (json!({}), StatusCode::BAD_REQUEST),
        (json!([]), StatusCode::BAD_REQUEST),
        (json!({"message": "  "}), StatusCode::BAD_REQUEST),
        (json!({"message": long}), StatusCode::BAD_REQUEST),
        (json!({"message": huge}), StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let response = server.call("POST", "/chat", &[], Some(body)).await;
        assert_eq!(response.status(), status);
        assert!(json_of(response).await["detail"].is_string());
    }
}

#[tokio::test]
async fn events_are_refused_when_pubsub_is_off_or_the_signature_is_wrong() {
    let request = || Request::builder().method("POST").uri("/events").body(Body::from("{}")).unwrap();
    let off = TestServer::start(&[]).await;
    assert_eq!(off.send(request()).await.status(), StatusCode::NOT_FOUND);
    let on = TestServer::start(&["--audience", "a", "--service-account", "b"]).await;
    assert_eq!(on.send(request()).await.status(), StatusCode::UNAUTHORIZED);
}
