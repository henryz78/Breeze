//! 「AI 找漫画」与「值不值得看」：模型、资料库与联网搜索都用本地 mock。

mod common;

use std::sync::{Arc, Mutex};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use breeze_core::db::repos;
use breeze_server::app;
use breeze_server::config::{BANGUMI_URL, TAVILY_URL};
use serde_json::{Value, json};

const FIND: &str = "/api/v1/ai/find";

/// 收到的请求：路径、`authorization`、body。
type Requests = Arc<Mutex<Vec<(String, String, Value)>>>;

#[derive(Clone)]
struct Mock {
    requests: Requests,
    /// 模型依次返回的消息。
    replies: Arc<Mutex<Vec<Value>>>,
}

async fn answer(State(mock): State<Mock>, request: Request) -> Response {
    let path = request.uri().path().to_string();
    let key = request.headers().get("authorization");
    let key = key.map_or("", |key| key.to_str().unwrap()).to_string();
    let body = axum::body::to_bytes(request.into_body(), usize::MAX)
        .await
        .unwrap();
    // GET 没有 body。
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let effort = body["reasoning_effort"].as_str();
    let is_rejected = body["model"] == "always-thinks" && matches!(effort, Some("off" | "none"));
    mock.requests
        .lock()
        .unwrap()
        .push((path.clone(), key, body));
    match path.as_str() {
        "/v0/search/subjects" => {
            let subject = json!({
                "name": "ホリミヤ",
                "name_cn": "堀与宫村同学",
                "infobox": [
                    { "key": "别名", "value": [{ "v": "堀与宫村" }] },
                    { "key": "连载结束", "value": "2021-03-18 (2021年4月号)" },
                ],
                "volumes": 16,
                "rating": { "score": 7.5, "total": 900 },
            });
            Json(json!({ "total": 1, "data": [subject] })).into_response()
        }
        // 联网搜索坏掉时不应中断查找。
        "/search" => (StatusCode::TOO_MANY_REQUESTS, "quota").into_response(),
        "/v1/models" => {
            let models = json!([
                { "id": "a", "name": "A", "supported_endpoints": ["/chat/completions"] },
                { "id": "b", "supported_endpoints": ["/messages"] },
                { "id": "c" },
            ]);
            Json(json!({ "data": models })).into_response()
        }
        "/v1/chat/completions" if is_rejected => {
            (StatusCode::BAD_REQUEST, "unsupported reasoning_effort").into_response()
        }
        "/v1/chat/completions" => {
            let mut replies = mock.replies.lock().unwrap();
            if replies.is_empty() {
                return (StatusCode::UNAUTHORIZED, "bad key").into_response();
            }
            Json(json!({
                "choices": [{ "message": replies.remove(0) }],
                "usage": { "prompt_tokens": 10, "completion_tokens": 2 },
            }))
            .into_response()
        }
        other => panic!("unexpected request: {other}"),
    }
}

/// 启动 mock，返回配置好的状态与收到的请求。
async fn state_with_replies(replies: Vec<Value>) -> (breeze_server::state::AppState, Requests) {
    let mock = Mock {
        requests: Requests::default(),
        replies: Arc::new(Mutex::new(replies)),
    };
    let requests = Arc::clone(&mock.requests);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(answer).with_state(mock);
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    let state = common::state_with(|config| {
        let url = format!("{base}/v1");
        let options = [
            ("BREEZE_AI_BASE_URL", url.as_str()),
            ("BREEZE_AI_KEY", "ai-key"),
            ("BREEZE_AI_MODEL", "test-model,always-thinks"),
            (
                "BREEZE_AI_EXTRA_BODY",
                r#"{ "thinking": "off", "model": "x" }"#,
            ),
            ("BREEZE_TAVILY_KEY", "web-key"),
            (TAVILY_URL, base.as_str()),
            (BANGUMI_URL, base.as_str()),
        ];
        let options = options.map(|(name, value)| (name.to_string(), value.to_string()));
        config.options.extend(options);
    });
    (state, requests)
}

fn call(id: &str, name: &str, args: Value) -> Value {
    json!({
        "id": id,
        "type": "function",
        "function": { "name": name, "arguments": args.to_string() },
    })
}

fn ask(text: &str) -> Value {
    json!({
        "sessionId": "session-1",
        "today": "2026-12-26",
        "blocked": ["同人"],
        "messages": [{ "role": "user", "text": text }],
    })
}

/// 发一次请求，返回所有事件。
async fn find(state: &breeze_server::state::AppState, body: Value) -> Vec<Value> {
    let response = common::post(&app(state.clone()), FIND, body).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.headers["content-type"], "text/event-stream");
    response
        .text()
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .map(|data| serde_json::from_str(data).unwrap())
        .collect()
}

const SOURCE_SCRIPT: &str = r#"
module.exports = {
  getInfo: async () => ({ name: 'Source', uuid: 'ai-source', version: '1.0.0' }),
  // 只认繁体书名。
  searchComic: async (args) => ({
    data: {
      items: args.keyword !== '堀與宮村' ? [] : [
        { id: 'broken', title: '堀與宮村' },
        { id: 'fan', title: '堀與宮村 同人', cover: {}, metadata: [] },
        { id: 'other', title: '別的漫畫', cover: {}, metadata: [] },
        { id: 'real', title: '堀與宮村', cover: {}, metadata: [{ type: 'tags', name: '分类', value: ['恋爱'] }] },
        { id: 'second', title: '堀與宮村 番外', cover: {}, metadata: [] },
        { id: 'third', title: '堀與宮村 短篇', cover: {}, metadata: [] },
      ],
      paging: { page: args.page, hasReachedMax: true },
    },
  }),
  getComicDetail: async () => ({
    data: { normal: { comicInfo: {
      metadata: [{ type: 'tags', name: '标签', value: ['校园', '恋爱'] }],
    } } },
  }),
};
"#;

#[tokio::test]
async fn recommends_only_comics_found_in_the_sources() {
    let (state, requests) = state_with_replies(vec![
        json!({
            "role": "assistant",
            "content": null,
            "reasoning_content": "先查资料库",
            "tool_calls": [
                call("a", "search_database", json!({ "tags": ["校园", "恋爱"], "sort": "rank" })),
                call("b", "web_search", json!({ "query": "校园恋爱漫画" })),
            ],
        }),
        json!({ "tool_calls": [call("c", "search_sources", json!({ "titles": ["堀与宫村"] }))] }),
        // 直接用文字作答时要提醒它交出可以点开的结果。
        json!({ "role": "assistant", "content": "推荐《堀与宫村》" }),
        json!({ "tool_calls": [call("d", "show_results", json!({
            "reply": "找到一部",
            "picks": [
                { "ref": "r1", "reason": "轻松的校园恋爱" },
                { "ref": "r1", "reason": "重复" },
                { "ref": "r9", "reason": "不存在" },
            ],
        }))] }),
    ])
    .await;
    common::install_script(&state, "ai-source", SOURCE_SCRIPT).await;

    let events = find(&state, ask("轻松的校园恋爱")).await;
    let steps: Vec<(&str, &str)> = events
        .iter()
        .filter(|event| event["type"] == "step")
        .map(|event| {
            let text = |key: &str| event[key].as_str().unwrap();
            (text("tool"), text("query"))
        })
        .collect();
    assert_eq!(
        steps,
        [
            ("search_database", "校园、恋爱"),
            ("web_search", "校园恋爱漫画"),
            ("search_sources", "堀与宫村"),
        ]
    );
    let last = events.last().unwrap();
    assert_eq!(last["type"], "result", "{last}");
    assert_eq!(last["result"]["reply"], "找到一部");
    let picks = last["result"]["picks"].as_array().unwrap();
    assert_eq!(picks.len(), 1);
    assert_eq!(picks[0]["source"], "ai-source");
    assert_eq!(picks[0]["item"]["id"], "real");
    assert_eq!(picks[0]["reason"], "轻松的校园恋爱");
    assert_eq!(picks[0]["tags"], json!(["校园"]));

    let overview = common::get(&app(state.clone()), "/api/v1/admin").await;
    let usage = overview.json()["aiUsage"].clone();
    let sum = |key: &str| -> u64 {
        let hours = usage.as_array().unwrap().iter();
        hours.map(|hour| hour[key].as_u64().unwrap()).sum()
    };
    assert_eq!((sum("calls"), sum("failures")), (4, 0), "{usage}");
    assert_eq!((sum("inputTokens"), sum("outputTokens")), (40, 8));

    let requests = requests.lock().unwrap();
    for (path, key, _) in requests.iter() {
        let expected = match path.as_str() {
            "/v1/chat/completions" => "Bearer ai-key",
            "/search" => "Bearer web-key",
            _ => "",
        };
        assert_eq!(key, expected, "{path}");
    }
    let database = requests
        .iter()
        .find(|(path, ..)| path == "/v0/search/subjects")
        .unwrap();
    assert_eq!(database.2["filter"]["rank"], json!([">0"]));
    let chats: Vec<&Value> = requests
        .iter()
        .filter(|(path, ..)| path == "/v1/chat/completions")
        .map(|(_, _, body)| body)
        .collect();
    assert_eq!(chats.len(), 4);
    assert_eq!(chats[0]["thinking"], "off");
    assert_eq!(chats[0]["model"], "test-model");
    let messages = chats[1]["messages"].as_array().unwrap();
    assert_eq!(messages[2]["reasoning_content"], "先查资料库");
    assert!(
        messages[3]["content"]
            .as_str()
            .unwrap()
            .contains("堀与宫村")
    );
    let database = messages[3]["content"].as_str().unwrap();
    let database: Value = serde_json::from_str(database).unwrap();
    assert_eq!(database["items"][0]["volumes"], 16);
    assert_eq!(database["items"][0]["ended"], "2021-03-18");
    assert!(messages[4]["content"].as_str().unwrap().contains("429"));
    // 只搜一个书名时，对得上的都给模型看。
    let messages = chats[2]["messages"].as_array().unwrap();
    let sources = messages.last().unwrap()["content"].as_str().unwrap();
    assert!(sources.contains("r3"), "{sources}");
}

const TAG_SOURCE_SCRIPT: &str = r#"
const comics = {
  1: ['推荐过的', ['中文']],
  2: ['标题没写', ['中文', 'NTR']],
  3: ['英文的', ['英文']],
  4: ['符合的', ['全彩', '中文']],
};
module.exports = {
  getInfo: async () => ({ name: 'Source', uuid: 'tag-source', version: '1.0.0' }),
  searchComic: async () => ({
    data: { items: Object.keys(comics).map((id) => (
      { id: Number(id), title: `流螢 ${comics[id][0]}`, cover: {}, metadata: [] }
    )) },
  }),
  getComicDetail: async (args) => ({
    data: { normal: { comicInfo: {
      metadata: [{ type: 'tags', name: '标签', value: comics[args.comicId][1] }],
    } } },
  }),
};
"#;

#[tokio::test]
async fn finds_by_the_real_tags_and_skips_shown_comics() {
    let search = json!({ "names": ["流萤"], "tags": ["R18", "中文/chinese"], "exclude": ["NTR"] });
    // 模型指出的其他版本；编号不存在的、就是这一部的、重复上传的（r2）不算。
    let pick = json!({ "ref": "r1", "reason": "符合", "others": ["r1", "r2", "r3", "r9"] });
    let results = json!({ "reply": "好", "picks": [pick] });
    let (state, requests) = state_with_replies(vec![
        json!({ "tool_calls": [call("a", "search_by_tags", search)] }),
        json!({ "tool_calls": [call("b", "show_results", results)] }),
    ])
    .await;
    let repeated = "  5: ['符合的', ['中文', '全彩']],\n};\nmodule";
    let script = TAG_SOURCE_SCRIPT.replace("};\nmodule", repeated);
    common::install_script(&state, "tag-source", &script).await;
    let mut body = ask("再来几部");
    body["shown"] = json!([{ "source": "tag-source", "id": "1" }]);

    let events = find(&state, body).await;
    assert_eq!(events[0]["query"], "流萤、R18、中文、-NTR");
    let pick = &events[1]["result"]["picks"][0];
    assert_eq!(pick["item"]["id"], 4, "{}", events[1]);
    assert_eq!(pick["tags"], json!(["中文", "全彩"]));
    let others = pick["others"].as_array().unwrap();
    assert_eq!(others.len(), 1, "{pick}");
    assert_eq!(others[0]["item"]["title"], "流螢 英文的");
    assert_eq!(others[0]["tags"], json!(["英文"]));

    let requests = requests.lock().unwrap();
    let messages = requests[1].2["messages"].as_array().unwrap();
    let output = messages.last().unwrap()["content"].as_str().unwrap();
    let output: Value = serde_json::from_str(output).unwrap();
    let matches = output["matches"].as_array().unwrap();
    assert_eq!(matches.len(), 3, "{output}");
    assert_eq!(matches[2]["title"], "流螢 英文的");
    assert_eq!(matches[2]["missing"], json!(["中文"]));
}

#[tokio::test]
async fn reads_the_next_page_only_when_too_few_match() {
    for (first_page, expected) in [(1, 2), (3, 3)] {
        let search = json!({ "names": ["流萤"], "tags": ["中文"] });
        let results = json!({ "reply": "好", "picks": [] });
        let (state, requests) = state_with_replies(vec![
            json!({ "tool_calls": [call("a", "search_by_tags", search)] }),
            json!({ "tool_calls": [call("b", "show_results", results)] }),
        ])
        .await;
        let ids = format!("(args.page === 1 ? [1, 2, 4].slice(0, {first_page}) : [5])");
        let script = TAG_SOURCE_SCRIPT
            .replace("searchComic: async ()", "searchComic: async (args)")
            .replace("Object.keys(comics)", &ids)
            .replace("};\nmodule", "  5: ['第二页的', ['中文']],\n};\nmodule");
        common::install_script(&state, "tag-source", &script).await;

        find(&state, ask("流萤的本子")).await;
        let requests = requests.lock().unwrap();
        let messages = requests[1].2["messages"].as_array().unwrap();
        let output = messages.last().unwrap()["content"].as_str().unwrap();
        let output: Value = serde_json::from_str(output).unwrap();
        let matches = output["matches"].as_array().unwrap();
        assert_eq!(matches.len(), expected, "{output}");
    }
}

#[tokio::test]
async fn uses_the_chosen_model_and_turns_off_thinking() {
    let results = json!({ "reply": "你好", "picks": [] });
    let finish = json!({ "tool_calls": [call("a", "show_results", results)] });
    let (state, requests) = state_with_replies(vec![finish; 3]).await;
    let router = app(state.clone());
    let models = common::get(&router, "/api/v1/ai/models").await.json();
    assert_eq!(models["models"], json!(["test-model", "always-thinks"]));

    let mut body = ask("你好");
    body["model"] = json!("always-thinks");
    for _ in 0..2 {
        let events = find(&state, body.clone()).await;
        assert_eq!(events.last().unwrap()["type"], "result", "{events:?}");
    }
    // 没有勾选的模型不能用，换成默认的。
    body["model"] = json!("expensive");
    body["thinking"] = json!(true);
    find(&state, body).await;
    let sent: Vec<Value> = requests
        .lock()
        .unwrap()
        .iter()
        .map(|(_, _, body)| json!([body["model"], body["reasoning_effort"]]))
        .collect();
    let expected = json!([
        ["always-thinks", "off"],
        ["always-thinks", "none"],
        ["always-thinks", "low"],
        // 试出来以后就直接用。
        ["always-thinks", "low"],
        ["test-model", null],
    ]);
    assert_eq!(json!(sent), expected);

    // 只列出能对话的模型。
    let listed = common::get(&router, "/api/v1/admin/ai-models").await;
    let expected = json!([{ "id": "a", "name": "A" }, { "id": "c", "name": "" }]);
    assert_eq!(listed.json()["models"], expected, "{}", listed.text());
}

#[tokio::test]
async fn uses_the_taste_and_remembers_preferences() {
    let search = json!({ "names": ["流萤"] });
    let results = json!({ "reply": "好", "picks": [], "remember": "不看 NTR" });
    let finish = json!({ "tool_calls": [call("c", "show_results", results)] });
    let (state, requests) = state_with_replies(vec![
        json!({ "tool_calls": [call("a", "get_reading_taste", json!({}))] }),
        json!({ "tool_calls": [call("b", "search_by_tags", search)] }),
        finish.clone(),
        finish,
    ])
    .await;
    common::install_script(&state, "tag-source", TAG_SOURCE_SCRIPT).await;
    for id in 1..=3 {
        let favorite = json!({
            "uniqueKey": format!("tag-source:{id}"),
            "source": "tag-source",
            "comicId": id.to_string(),
            "title": format!("收藏 {id}"),
            "description": "",
            "cover": {},
            "creator": {},
            "titleMeta": [],
            "metadata": [
                { "type": "tags", "name": "标签", "value": [{ "name": "纯爱" }] },
                { "type": "author", "name": "作者", "value": [{ "name": "某作者" }] },
            ],
        });
        repos::favorites::put(state.db.handle(), &favorite).unwrap();
    }

    let events = find(&state, ask("按我的口味推荐")).await;
    let result = &events.last().unwrap()["result"];
    assert_eq!(result["remembered"], "不看 NTR", "{events:?}");
    // 已经记过的不重复记。
    let events = find(&state, ask("再来")).await;
    assert_eq!(events.last().unwrap()["result"]["remembered"], "");

    let requests = requests.lock().unwrap();
    let output = |index: usize| -> Value {
        let messages = requests[index].2["messages"].as_array().unwrap();
        serde_json::from_str(messages.last().unwrap()["content"].as_str().unwrap()).unwrap()
    };
    let taste = output(1);
    assert_eq!(taste["count"], 3, "{taste}");
    assert_eq!(taste["tags"], json!(["纯爱×6"]));
    assert_eq!(taste["authors"], json!(["某作者×6"]));
    assert_eq!(taste["comics"][0]["tags"], json!(["纯爱"]));
    assert!(taste["comics"][0]["source"].is_string(), "{taste}");
    // 收藏过的不再推荐。
    let matches = output(2)["matches"].clone();
    assert_eq!(matches.as_array().unwrap().len(), 1, "{matches}");
    let prompt = |index: usize| requests[index].2["messages"][0]["content"].to_string();
    assert!(!prompt(0).contains("长期偏好，默认"));
    assert!(prompt(3).contains("不看 NTR"));
}

#[tokio::test]
async fn looks_up_comics_before_naming_them() {
    let (state, requests) = state_with_replies(vec![
        json!({ "content": "可以看《日常》" }),
        json!({ "content": "没有找到" }),
        json!({ "content": "《日常》评分更高" }),
    ])
    .await;

    let events = find(&state, ask("更搞笑一点的")).await;
    assert_eq!(events.last().unwrap()["result"]["reply"], "没有找到");
    // 推荐过的可以直接回答。
    let mut body = ask("哪部评分更高");
    let answer = json!({ "role": "assistant", "text": "1. 《日常》评分 8.5" });
    let messages = body["messages"].as_array_mut().unwrap();
    messages.insert(0, json!({ "role": "user", "text": "搞笑的" }));
    messages.insert(1, answer);
    let events = find(&state, body).await;
    assert_eq!(events[0]["result"]["reply"], "《日常》评分更高");
    let requests = requests.lock().unwrap();
    let messages = requests[1].2["messages"].to_string();
    assert!(messages.contains("要先查过"), "{messages}");
}

#[tokio::test]
async fn filters_by_length_and_marks_recommended_comics() {
    let database = json!({ "tags": ["恋爱"], "max_volumes": 2 });
    let results = json!({ "reply": "没有", "picks": [] });
    let (state, requests) = state_with_replies(vec![
        json!({ "tool_calls": [
            call("a", "search_database", database),
            call("b", "search_sources", json!({ "titles": ["堀与宫村"] })),
        ] }),
        json!({ "tool_calls": [call("c", "show_results", results)] }),
    ])
    .await;
    common::install_script(&state, "ai-source", SOURCE_SCRIPT).await;
    let mut body = ask("短一点的");
    body["shown"] = json!([{ "source": "ai-source", "id": "real" }]);

    find(&state, body).await;
    let requests = requests.lock().unwrap();
    let messages = requests.last().unwrap().2["messages"].as_array().unwrap();
    let output = |index: usize| -> Value {
        serde_json::from_str(messages[index]["content"].as_str().unwrap()).unwrap()
    };
    // 资料库里的那部有 16 册。
    assert_eq!(output(3)["items"], json!([]));
    let matches = output(4)["results"][0]["matches"].clone();
    assert_eq!(matches[0]["recommended"], true, "{matches}");
    assert_eq!(matches[1]["recommended"], false, "{matches}");
}

#[tokio::test]
async fn recommends_only_comics_with_chapters() {
    let search = json!({ "titles": ["堀与宫村"] });
    let finish = |picks: Value| {
        let args = json!({ "reply": "结果", "picks": picks });
        json!({ "tool_calls": [call("b", "show_results", args)] })
    };
    let good = json!({ "ref": "r1", "reason": "好看" });
    let empty = json!({ "ref": "r3", "reason": "好看" });
    let (state, requests) = state_with_replies(vec![
        json!({ "tool_calls": [call("a", "search_sources", search)] }),
        finish(json!([good, empty])),
        finish(json!([good])),
    ])
    .await;
    // 一个漫画源里全都没有章节，另一个只有短篇没有。
    let script = |uuid: &str, eps: &str| {
        let eps = format!("data: {{ normal: {{ eps: {eps}, comicInfo:");
        SOURCE_SCRIPT
            .replace("ai-source", uuid)
            .replace("getComicDetail: async ()", "getComicDetail: async (args)")
            .replace("data: { normal: { comicInfo:", &eps)
    };
    common::install_script(&state, "locked", &script("locked", "[]")).await;
    let some = "args.comicId === 'third' ? [] : [{}]";
    common::install_script(&state, "open", &script("open", some)).await;

    let events = find(&state, ask("找一部")).await;
    let picks = events.last().unwrap()["result"]["picks"].clone();
    assert_eq!(picks.as_array().unwrap().len(), 1, "{picks}");
    assert_eq!(picks[0]["source"], "open");
    let requests = requests.lock().unwrap();
    let messages = requests.last().unwrap().2["messages"].as_array().unwrap();
    let sources = messages[3]["content"].as_str().unwrap();
    let sources: Value = serde_json::from_str(sources).unwrap();
    let unreadable = sources["unreadableSources"].as_array().unwrap();
    assert_eq!(unreadable.len(), 1, "{sources}");
    let refused = messages[5]["content"].as_str().unwrap();
    assert!(refused.contains("r3 没有章节"), "{refused}");
}

#[tokio::test]
async fn lists_other_sources_of_the_same_comic() {
    let search = json!({ "titles": ["堀与宫村"] });
    let results = json!({ "reply": "好", "picks": [{ "ref": "r1", "reason": "好看" }] });
    let (state, _) = state_with_replies(vec![
        json!({ "tool_calls": [call("a", "search_sources", search)] }),
        json!({ "tool_calls": [call("b", "show_results", results)] }),
    ])
    .await;
    for uuid in ["one", "two"] {
        let script = SOURCE_SCRIPT.replace("ai-source", uuid);
        common::install_script(&state, uuid, &script).await;
    }

    let events = find(&state, ask("找一部")).await;
    let pick = &events.last().unwrap()["result"]["picks"][0];
    let others = pick["others"].as_array().unwrap();
    assert_eq!(others.len(), 1, "{pick}");
    assert_eq!(others[0]["item"]["id"], "real");
    assert_ne!(others[0]["source"], pick["source"]);
}

#[tokio::test]
async fn hands_back_picks_with_unwanted_tags() {
    let finish = |id: &str, avoid: Value, picks: Value| {
        let args = json!({ "reply": "结果", "avoid": avoid, "picks": picks });
        json!({ "tool_calls": [call(id, "show_results", args)] })
    };
    let picks = json!([{ "ref": "r1", "reason": "其实不算校园" }]);
    let (state, requests) = state_with_replies(vec![
        json!({ "tool_calls": [call("a", "search_sources", json!({ "titles": ["堀与宫村"] }))] }),
        finish("b", json!(["校園/school"]), picks.clone()),
        // 重新提交时漏写了 avoid 也照样拦下。
        finish("c", json!([]), picks),
        finish("d", json!([]), json!([])),
    ])
    .await;
    common::install_script(&state, "ai-source", SOURCE_SCRIPT).await;

    let events = find(&state, ask("恋爱漫画，不要校园")).await;
    assert_eq!(events.last().unwrap()["result"]["picks"], json!([]));
    let requests = requests.lock().unwrap();
    let messages = requests.last().unwrap().2["messages"].to_string();
    assert_eq!(messages.matches("r1 标了用户不要的标签").count(), 2);
}

#[tokio::test]
async fn summarizes_long_conversations() {
    let (state, requests) = state_with_replies(vec![
        json!({ "content": "喜欢治愈系" }),
        json!({ "content": "没有找到" }),
    ])
    .await;
    let mut body = ask("还有吗");
    let long = "长".repeat(20_001);
    body["summary"] = json!("不看恐怖");
    body["messages"] = json!([
        { "role": "user", "text": long },
        { "role": "assistant", "text": "第一次回答" },
        { "role": "user", "text": "第二问" },
        { "role": "assistant", "text": "第二次回答" },
        { "role": "user", "text": "第三问" },
        { "role": "assistant", "text": "第三次回答" },
        { "role": "user", "text": "还有吗" },
    ]);

    let events = find(&state, body).await;
    assert_eq!(events[0]["tool"], "summarize", "{events:?}");
    let summary = json!({ "type": "summary", "text": "喜欢治愈系", "messages": 2 });
    assert_eq!(events[1], summary);
    assert_eq!(events[2]["result"]["reply"], "没有找到");
    let requests = requests.lock().unwrap();
    assert!(requests[0].2.get("tools").is_none());
    let sent = requests[0].2["messages"].to_string();
    assert!(sent.contains("不看恐怖") && sent.contains("第一次回答"));
    assert!(!sent.contains("第二问"));
    // 最近两轮保留原文，更早的只剩摘要。
    let messages = requests[1].2["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 6);
    assert!(messages[0].to_string().contains("喜欢治愈系"));
    assert_eq!(messages[1]["content"], "第二问");
}

#[tokio::test]
async fn sends_the_picture_and_wraps_up_in_time() {
    let search = json!({ "tool_calls": [call("a", "web_search", json!({ "query": "x" }))] });
    // 第一次查找：收尾时仍想搜索，最后一次机会才交结果；第二次查找：始终不交结果。
    let mut replies = vec![search; 15];
    let results = json!({ "reply": "没有认出来", "picks": [] });
    let answer = json!({ "tool_calls": [call("b", "show_results", results)] });
    replies.insert(7, answer);
    let (state, requests) = state_with_replies(replies).await;
    let mut body = ask("");
    body["messages"][0]["image"] = json!("data:image/png;base64,AAAA");

    let events = find(&state, body.clone()).await;
    assert_eq!(events.len(), 6, "{events:?}");
    assert_eq!(events[5]["result"]["reply"], "没有认出来");
    let events = find(&state, body).await;
    assert_eq!(events.last().unwrap()["type"], "error");
    let requests = requests.lock().unwrap();
    let chats: Vec<&Value> = requests
        .iter()
        .filter(|(path, ..)| path == "/v1/chat/completions")
        .map(|(_, _, body)| body)
        .collect();
    assert_eq!(chats.len(), 16);
    // 联网搜索另有上限。
    let web_searches = requests.iter().filter(|(path, ..)| path == "/search");
    assert_eq!(web_searches.count(), 8);
    assert_eq!(chats[0]["tools"].as_array().unwrap().len(), 6);
    assert_eq!(chats[5]["tools"].as_array().unwrap().len(), 2);
    assert_eq!(chats[7]["tools"].as_array().unwrap().len(), 1);
    let content = &chats[0]["messages"][1]["content"];
    assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
}

#[tokio::test]
async fn reports_provider_errors_and_missing_configuration() {
    let (state, _) = state_with_replies(Vec::new()).await;
    let events = find(&state, ask("x")).await;
    let message = events[0]["message"].as_str().unwrap();
    assert!(message.contains("401"), "{message}");

    let router = app(state);
    let status = common::get(&router, "/api/v1/auth/status").await.json();
    assert_eq!(status["aiEnabled"], json!(true));
    let mut body = ask("x");
    body["messages"][0]["image"] = json!("http://127.0.0.1/a.png");
    let response = common::post(&router, FIND, body).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);

    let router = app(common::state());
    let status = common::get(&router, "/api/v1/auth/status").await.json();
    assert_eq!(status["aiEnabled"], json!(false));
    let response = common::post(&router, FIND, ask("x")).await;
    assert_eq!(response.json()["error"]["reason"], "ai_not_configured");
}

const REVIEW_SOURCE_SCRIPT: &str = r#"
const comment = (content, replies = []) => ({ content, author: { name: '某个用户' }, replies });
module.exports = {
  getInfo: async () => ({ name: 'Source', uuid: 'review-source', version: '1.0.0' }),
  getComicDetail: async (args) => ({
    data: { normal: {
      comicInfo: {
        title: args.comicId === 'fan' ? '堀與宮村 同人' : '堀與宮村',
        description: '校园恋爱故事',
        metadata: [{ type: 'tags', name: '标签', value: [{ name: '校园' }] }],
      },
      eps: [{}, {}],
    } },
  }),
  getCommentFeed: async (args) => {
    if (args.comicId === 'fan') throw new Error('no comments');
    return { data: args.page === 1
      ? { items: [comment('很甜', [comment('同意')]), comment('廣告')], paging: { hasReachedMax: false } }
      : { items: [comment('很甜'), comment('后期注水')], paging: { hasReachedMax: true } } };
  },
};
"#;

#[tokio::test]
async fn reviews_a_comic_from_its_details_and_comments() {
    let review = json!({
        "verdict": " 值得看 ",
        "about": "校園戀愛，什么",
        "good": ["甜", "2", "3", "4"],
        "bad": ["后期注水"],
        "notes": [],
    });
    let reply = json!({ "tool_calls": [call("a", "show_review", review)] });
    let replies = vec![reply.clone(), reply, json!({ "content": "不调用" })];
    let (state, requests) = state_with_replies(replies).await;
    common::install_script(&state, "review-source", REVIEW_SOURCE_SCRIPT).await;
    let router = app(state);
    let body = |id: &str| {
        json!({
            "sessionId": "session-1",
            "source": "review-source",
            "comicId": id,
            "extern": { "a": 1 },
            "language": "zh-CN",
            "blocked": ["广告"],
        })
    };
    const REVIEW: &str = "/api/v1/ai/review";

    let response = common::post(&router, REVIEW, body("real")).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let review = response.json();
    assert_eq!(review["verdict"], "值得看");
    assert_eq!(review["about"], "校园恋爱，什么");
    assert_eq!(review["good"], json!(["甜", "2", "3"]));
    assert_eq!(review["comments"], 3);
    assert_eq!(review["score"], 7.5);

    // 没有评论也能总结，但没有优缺点；书名不一样时不能用原作的评分。
    let review = common::post(&router, REVIEW, body("fan")).await.json();
    assert_eq!(review["comments"], 0, "{review}");
    assert_eq!(review["good"], json!([]));
    assert_eq!(review["score"], Value::Null);

    let response = common::post(&router, REVIEW, body("real")).await;
    assert_eq!(response.status, StatusCode::BAD_GATEWAY);

    let requests = requests.lock().unwrap();
    let chats = requests
        .iter()
        .filter(|(path, ..)| path == "/v1/chat/completions");
    let facts: Vec<&str> = chats
        .map(|(_, _, body)| body["messages"][1]["content"].as_str().unwrap())
        .collect();
    let first: Value = serde_json::from_str(facts[0]).unwrap();
    assert_eq!(first["comments"], json!(["后期注水", "很甜", "同意"]));
    assert_eq!(first["metadata"]["标签"], json!(["校园"]));
    assert_eq!(first["bangumi"]["votes"], 900);
    assert!(!facts[0].contains("某个用户"));
    assert!(!facts[1].contains("bangumi"));
}
