use super::*;
use axum::{Router, body::Bytes, extract::Query, http::Uri};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

fn entry(name: &str) -> Value {
    let file = name.ends_with(".jar") || name == MARK;
    json!({"name":name,"file":file,"directory":!file,"mode":"","mode_bits":"","size":0,"size_physical":0,
    "editable":true,"inner_editable":true,"symlink":false,"virtual":false,"mime":"",
    "created":"2026-01-01T00:00:00Z","modified":"2026-01-01T00:00:00Z"})
}

fn server(id: Uuid) -> Value {
    json!({"state":"offline","is_suspended":false,
    "utilization":{"memory_bytes":0,"memory_limit_bytes":0,"disk_bytes":0,"state":"offline","network":{"rx_bytes":0,"rx_packets":0,"tx_bytes":0,"tx_packets":0},"cpu_absolute":0,"cpu_limit_absolute":0,"uptime":0},
    "configuration":{"uuid":id,"meta":{"name":"test","description":""},"suspended":false,"invocation":"","skip_egg_scripts":false,"environment":{},"labels":{},"backups":[],"database_backups":[],"schedules":[],
    "allocations":{"force_outgoing_ip":false,"mappings":{}},"build":{"memory_limit":0,"overhead_memory":0,"swap":0,"cpu_limit":0,"disk_space":0,"oom_disabled":false,"bandwidth":{"upload":0,"download":0}},
    "mounts":[],"devices":[],"firewall":[],"egg":{"id":id,"file_denylist":[]},"container":{"image":"","hugepages_passthrough_enabled":false,"kvm_passthrough_enabled":false,"seccomp":{"remove_allowed":[]}},
    "auto_kill":{"enabled":false,"seconds":0},"auto_start_behavior":"never","features":{}}})
}

#[tokio::test]
async fn stage_and_recover_from_failed_move() {
    let id = Uuid::new_v4();
    let events = Arc::new(Mutex::new(Vec::new()));
    let log = events.clone();
    let app=Router::new().fallback(move|uri:Uri,Query(params):Query<HashMap<String,String>>,body:Bytes|{
        let log=log.clone();
        async move{
            let data=match uri.path().rsplit('/').next().unwrap(){
                "create-directory"|"pull"|"decompress"=>json!({}),
                "fingerprints"=>json!({"fingerprints":{"server-pack.zip":"a".repeat(40)}}),
                "write"=>{assert_eq!(serde_json::from_slice::<Value>(&body).unwrap()["backup"],json!(id));json!({})},
                "list"=>{
                    let rows=match params["directory"].as_str(){
                        "/" if log.lock().unwrap().len()==2=>vec![entry("world"),entry("stage"),entry(&format!(".cf-backup-{id}"))],
                        d if d==format!("/.cf-backup-{id}")=>vec![entry("mods")],
                        "/"=>vec![entry("world"),entry("mods")],
                        "/stage/mods"=>vec![entry("example.jar")],
                        "/stage"=>vec![entry("mods")],
                        _=>panic!()
                    };
                    json!({"total":rows.len(),"entries":rows,"uploads":[],"filesystem_primary":true,"filesystem_writable":true,"filesystem_fast":true})
                }
                "rename"=>{
                    let request:Value=rmp_serde::from_slice(&body).unwrap();
                    let mut moves=log.lock().unwrap();
                    moves.push(request["files"][0].clone());
                    json!({"renamed":if moves.len()==2{0}else{1}})
                }
                _=>server(id)
            };
            rmp_serde::to_vec_named(&data).unwrap()
        }
    });
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let client = WingsClient::new(
        format!("http://{}", socket.local_addr().unwrap()),
        String::new(),
    );
    let task = tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let t = Target {
        client,
        id,
        links: vec![],
        cross_catalog: false,
    };
    let pack = |hash| catalog::Download {
        url: "https://edge.forgecdn.net/example.zip".into(),
        hash,
        receipt: json!({}),
    };
    assert!(
        format!(
            "{:#}",
            t.stage("bad", pack("b".repeat(40)), id).await.unwrap_err()
        )
        .contains("Checksum mismatch")
    );
    assert_eq!(
        t.stage("stage", pack("a".repeat(40)), id).await.unwrap(),
        "stage"
    );
    let err = t.swap("stage", id).await.unwrap_err();
    assert!(format!("{err:#}").contains("Incomplete move"), "{err:#}");
    assert!(!recovery::pending(id).unwrap());
    t.swap("stage", Uuid::new_v4()).await.unwrap();
    let moves = events.lock().unwrap();
    assert_eq!(moves.len(), 5);
    assert_eq!(moves[4], json!({"from":"stage/mods","to":"mods"}));
    assert_eq!(moves[0]["from"], "mods");
    assert_eq!(moves[2]["from"], moves[0]["to"]);
    assert_eq!(moves[2]["to"], "mods");
    task.abort();
}
