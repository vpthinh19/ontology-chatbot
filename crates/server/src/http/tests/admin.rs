use super::*;

/// Đăng nhập, trả giá trị cookie để gửi kèm các yêu cầu sau.
async fn login(server: &TestServer) -> String {
    let response = server.call("POST", "/admin/login", &[], Some(json!({"key": ADMIN_TOKEN}))).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response.headers()["set-cookie"].to_str().unwrap().to_owned();
    for attribute in ["HttpOnly", "Secure", "SameSite=Strict", "Path=/api"] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    cookie.split(';').next().unwrap().to_owned()
}

fn concept(label: &str) -> Value {
    json!({
        "class": "KhaiNiem", "label": label, "statements": [
            {"property": "loaiKhaiNiem", "value": "KhaiNiemHocVu"},
            {"property": "noiDung", "value": "Nội dung.", "source": "Nguon1052", "coordinate": "Điều 99"},
        ],
    })
}

#[tokio::test]
async fn admin_routes_do_not_exist_without_an_admin_token() {
    let server = TestServer::start(&["--admin-token="]).await;
    assert_eq!(server.call("GET", "/admin/schema", &[], None).await.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_session_works_until_it_is_closed_even_if_the_cookie_was_copied() {
    let server = TestServer::start(&[]).await;
    assert_eq!(server.call("GET", "/admin/schema", &[], None).await.status(), StatusCode::UNAUTHORIZED);
    let cookie = login(&server).await;
    let headers = [("cookie", cookie.as_str())];
    let response = server.call("GET", "/admin/session", &headers, None).await;
    assert_eq!(json_of(response).await, json!({"ok": true, "chatLog": true}));

    assert_eq!(server.call("POST", "/admin/logout", &headers, None).await.status(), StatusCode::OK);
    assert_eq!(server.call("GET", "/admin/session", &headers, None).await.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn guessing_the_password_locks_only_the_guesser() {
    let server = TestServer::start(&[]).await;
    let attempt = async |ip: &str, key: &str| {
        server.call("POST", "/admin/login", &[("x-client-ip", ip)], Some(json!({ "key": key }))).await.status()
    };
    for _ in 0..5 {
        assert_eq!(attempt("10.0.0.1", "đoán").await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(attempt("10.0.0.1", ADMIN_TOKEN).await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(attempt("10.0.0.2", ADMIN_TOKEN).await, StatusCode::OK);
}

#[tokio::test]
async fn the_schema_describes_the_form_of_each_class() {
    let server = TestServer::start(&[]).await;
    let (_, body) = server.admin("GET", "/admin/schema", None).await;
    let classes = body["classes"].as_array().unwrap();
    let class = |name: &str| classes.iter().find(|class| class["name"] == name).unwrap();
    let field = |class: &Value, name: &str| {
        class["fields"].as_array().unwrap().iter().find(|field| field["property"] == name).unwrap().clone()
    };
    let content = field(class("ThuTucHocVu"), "noiDung");
    assert_eq!((&content["kind"], &content["sourced"]), (&json!("text"), &json!(true)));
    assert_eq!(field(class("ThuTucHocVu"), "nopTai")["target"], "ChuThe");
    let kinds = field(class("Nguon"), "loaiNguon");
    assert!(kinds["choices"].as_array().unwrap().contains(&json!({"id": "QuyChe", "label": "Quy chế"})));
    assert!(class("ThuTucHocVu")["count"].as_u64().unwrap() > 0);
}

#[tokio::test]
async fn an_edit_is_saved_answered_by_the_chatbot_and_audited() {
    let server = TestServer::start(&[]).await;
    let (status, body) = server.admin("POST", "/admin/entities", Some(concept("Khái niệm zyzzyva"))).await;
    assert_eq!((status, &body["id"]), (StatusCode::CREATED, &json!("KhaiNiemZyzzyva")));

    let response = server.call("POST", "/chat", &[], Some(json!({"message": "zyzzyva"}))).await;
    assert_eq!(events_of(response).await.last().unwrap()["content"], "Mục: Khái niệm zyzzyva");

    let (_, view) = server.admin("GET", "/admin/entities/KhaiNiemZyzzyva", None).await;
    assert_eq!(view["statements"][1]["coordinate"], "Điều 99");
    let (status, _) = server.admin("DELETE", "/admin/entities/KhaiNiemZyzzyva?version=cu", None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let path = format!("/admin/entities/KhaiNiemZyzzyva?version={}", view["version"].as_str().unwrap());
    assert_eq!(server.admin("DELETE", &path, None).await.0, StatusCode::OK);

    let mut actions = Vec::new();
    for day in std::fs::read_dir(server._folder.path().join("audit")).unwrap() {
        for file in std::fs::read_dir(day.unwrap().path()).unwrap() {
            let entry: Value = serde_json::from_slice(&std::fs::read(file.unwrap().path()).unwrap()).unwrap();
            actions.push(format!("{} {}", entry["action"].as_str().unwrap(), entry["target"].as_str().unwrap()));
        }
    }
    actions.sort();
    assert_eq!(actions, ["entity.create KhaiNiemZyzzyva", "entity.delete KhaiNiemZyzzyva"]);
}

#[tokio::test]
async fn a_refused_edit_says_where_each_problem_is() {
    let server = TestServer::start(&[]).await;
    let mut form = concept("Mục thiếu nội dung");
    form["statements"].as_array_mut().unwrap().pop();
    let (status, body) = server.admin("POST", "/admin/entities", Some(form)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["errors"], json!(["Mục thiếu nội dung · nội dung: thiếu giá trị bắt buộc"]));

    let form = json!({"name": "x", "label": "", "fields": []});
    let (status, body) = server.admin("POST", "/admin/classes", Some(form)).await;
    let parts: Vec<_> = body["details"].as_array().unwrap().iter().map(|problem| &problem["where"]).collect();
    assert_eq!((status, parts), (StatusCode::BAD_REQUEST, vec![&json!("label"), &json!("name")]));
}

#[tokio::test]
async fn a_class_can_be_created_and_deleted() {
    let server = TestServer::start(&[]).await;
    let field = json!({"property": "noiDung", "name": "nội dung", "kind": "text", "required": true, "sourced": true});
    let form = json!({"name": "LoaiThu", "label": "Loại thử", "altLabels": false, "fields": [field]});
    assert_eq!(server.admin("POST", "/admin/classes", Some(form)).await.0, StatusCode::CREATED);
    let (_, schema) = server.admin("GET", "/admin/schema", None).await;
    let class = schema["classes"].as_array().unwrap().iter().find(|class| class["name"] == "LoaiThu").unwrap();
    assert_eq!(class["count"], 0);
    let path = format!("/admin/classes/LoaiThu?version={}", class["version"].as_str().unwrap());
    assert_eq!(server.admin("DELETE", &path, None).await.0, StatusCode::OK);
}

#[tokio::test]
async fn chats_can_be_listed_reviewed_and_deleted() {
    let server = TestServer::start(&[]).await;
    let session = "20260901T080000-0a1b2c";
    let ask = Some(json!({"message": "bóng đá", "session": session}));
    events_of(server.call("POST", "/chat", &[], ask).await).await;

    let (_, body) = server.admin("GET", "/admin/chats?days=366&view=says_missing", None).await;
    assert_eq!(body["items"][0]["session"], session);
    let (_, body) = server.admin("GET", "/admin/chats?days=366&view=la-lam", None).await;
    assert_eq!(body["items"].as_array().unwrap().len(), 1);

    let (_, body) = server.admin("GET", &format!("/admin/chats/{session}"), None).await;
    let path = format!("/admin/chats/{session}/{}", body["turns"][0]["id"].as_str().unwrap());
    let (_, body) = server.admin("PUT", &path, Some(json!({"state": "can-bo-sung", "note": "thêm"}))).await;
    assert_eq!(body["review"]["state"], "can-bo-sung");
    assert_eq!(server.admin("PUT", &path, Some(json!({"state": "lạ"}))).await.0, StatusCode::BAD_REQUEST);
    assert_eq!(server.admin("DELETE", &path, None).await.0, StatusCode::OK);
    assert_eq!(server.admin("GET", &format!("/admin/chats/{session}"), None).await.0, StatusCode::NOT_FOUND);
}
