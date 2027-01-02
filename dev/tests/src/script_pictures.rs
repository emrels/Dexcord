//! The pictures a plugin shows people with: what may be one, and what the
//! client is given and answered. The `script_` tests need the built engine
//! (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::manifest;
use dexplugin::record::content_hash;
use dexplugin::{package, LoadedPlugin};
use dexproxy::{
    PluginProxyInterceptor, ProxyInterceptor, RestRequest, RestRequestAction, RestResponse,
    RestResponseAction,
};
use serde_json::{json, Value};
use std::path::Path;

/// The beginnings of two PNG files, each 64 pixels on a side.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40first";
const BANNER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x40\0\0\0\x40second";

const SHOWS: &str = r#"export default (dx) => {
    dx.on("userView", (user) => {
        if (user.username === "ada") user.avatar = "images/cat.png";
        if (user.username === "eve") { user.avatar = null; user.banner = "images/banner.png"; }
        if (user.username === "sly") user.avatar = "images/other.png";
    });
    dx.on("memberView", (member) => {
        if (member.username !== "ada") return;
        member.avatar = "images/cat.png";
        member.banner = null;
    });
};"#;

/// A plugin in `folder` that lists its two pictures and runs `SHOWS`.
fn plugin(folder: &Path) -> LoadedPlugin {
    std::fs::create_dir_all(folder.join("images")).unwrap();
    std::fs::write(folder.join("images/cat.png"), PNG).unwrap();
    std::fs::write(folder.join("images/banner.png"), BANNER).unwrap();
    std::fs::write(folder.join("images/other.png"), PNG).unwrap();
    std::fs::write(folder.join("dexcord-plugin.toml"), "# read by the test").unwrap();
    std::fs::write(folder.join("main.js"), SHOWS).unwrap();
    let mut manifest = manifest(r#""view.users""#, "").unwrap();
    manifest.about.images = vec!["images/cat.png".into(), "images/banner.png".into()];
    LoadedPlugin {
        manifest,
        path: folder.to_path_buf(),
        code: SHOWS.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    }
}

#[test]
fn only_png_files_of_the_plugins_own_are_its_pictures() {
    let folder = tempfile::tempdir().unwrap();
    let mut plugin = plugin(folder.path());
    let images = package::images(folder.path(), &plugin.manifest).unwrap();
    assert_eq!(images["images/cat.png"], PNG);
    let files = package::package_files(folder.path(), &plugin.manifest).unwrap();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert!(names.contains(&"images/banner.png") && !names.contains(&"images/other.png"));

    let before = content_hash(folder.path(), &plugin.manifest).unwrap();
    std::fs::write(folder.path().join("images/cat.png"), BANNER).unwrap();
    assert_ne!(
        content_hash(folder.path(), &plugin.manifest).unwrap(),
        before
    );

    let mut why = |listed: &str| {
        plugin.manifest.about.images = vec![listed.to_string()];
        package::images(folder.path(), &plugin.manifest)
            .unwrap_err()
            .to_string()
    };
    assert!(why("images/Cat.png").contains("by that very name"));
    assert!(why("images/none.png").contains("by that very name"));
    std::fs::write(folder.path().join("images/cat.png"), b"GIF89a").unwrap();
    assert!(why("images/cat.png").contains("not a PNG"));
    // One that declares itself too large to be drawn.
    let mut wide = PNG.to_vec();
    wide[16..20].copy_from_slice(&(package::MAX_IMAGE_SIDE + 1).to_be_bytes());
    std::fs::write(folder.path().join("images/cat.png"), wide).unwrap();
    assert!(why("images/cat.png").contains("pixels wide or high"));
    let mut large = PNG.to_vec();
    large.resize(package::MAX_IMAGE_BYTES as usize + 1, 0);
    std::fs::write(folder.path().join("images/cat.png"), large).unwrap();
    assert!(why("images/cat.png").contains("too large"));
}

#[test]
fn a_manifest_lists_only_png_paths_inside_the_folder() {
    for (listed, fits) in [
        ("cat.png", true),
        ("images/cat.png", true),
        ("../cat.png", false),
        ("/cat.png", false),
        (r"images\\cat.png", false),
        ("node_modules/cat.png", false),
        ("cat.gif", false),
        ("1/2/3/4/5/6/7/8/cat.png", true),
        ("1/2/3/4/5/6/7/8/9/cat.png", false),
    ] {
        let toml = format!("images = ['{listed}']\n[reasons]\n\"view.users\" = \"x\"");
        let read = manifest(r#""view.users""#, &toml).unwrap();
        assert_eq!(read.validate().is_ok(), fits, "{listed}");
    }
}

#[test]
fn a_picture_is_not_read_through_a_link() {
    let folder = tempfile::tempdir().unwrap();
    let mut plugin = plugin(folder.path());
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("cat.png"), PNG).unwrap();
    // A junction needs no right of its own, as a link does.
    let made = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(folder.path().join("linked"))
        .arg(outside.path())
        .output()
        .unwrap();
    assert!(made.status.success());
    plugin.manifest.about.images = vec!["linked/cat.png".into()];
    let why = package::images(folder.path(), &plugin.manifest).unwrap_err();
    assert!(why.to_string().contains("of the plugin's own"), "{why}");
}

#[test]
fn a_picture_in_a_folder_stays_in_a_packed_plugin() {
    let folder = tempfile::tempdir().unwrap();
    let mut plugin = plugin(folder.path());
    let listed = "name = \"demo\"\nversion = \"1.0.0\"\ndescription = \"d\"\n\
                  main = \"main.js\"\npermissions = [\"view.users\"]\n\
                  images = [\"images/cat.png\"]\n[reasons]\n\"view.users\" = \"x\"\n";
    std::fs::write(folder.path().join("dexcord-plugin.toml"), listed).unwrap();
    plugin.manifest.about.images = vec!["images/cat.png".into()];
    let out = tempfile::tempdir().unwrap();
    let archive = out.path().join("demo.zip");
    package::pack(folder.path(), &plugin.manifest, &archive, None).unwrap();
    let unpacked = out.path().join("unpacked");
    std::fs::create_dir(&unpacked).unwrap();
    package::unpack(&archive, &unpacked).unwrap();
    let images = package::images(&unpacked, &plugin.manifest).unwrap();
    assert_eq!(images["images/cat.png"], PNG);
}

fn asked(host: &str, uri: &str) -> RestRequest {
    RestRequest {
        method: "GET".to_string(),
        uri: uri.to_string(),
        host: host.to_string(),
        headers: Default::default(),
        body: Vec::new(),
    }
}

/// What the proxy itself answers, if it does.
async fn answer(running: &PluginProxyInterceptor, host: &str, uri: &str) -> Option<RestResponse> {
    match running.on_rest_request(asked(host, uri)).await {
        RestRequestAction::Respond(answer) => Some(answer),
        _ => None,
    }
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_pictures_are_given_to_the_client_and_served_by_the_proxy() {
    let folder = tempfile::tempdir().unwrap();
    let running =
        PluginProxyInterceptor::from_plugins(vec![(plugin(folder.path()), Default::default())])
            .await
            .unwrap();

    let user = |id: &str, name: &str| json!({ "id": id, "username": name, "global_name": null, "avatar": "real" });
    let mut eve = user("3", "eve");
    eve["banner"] = Value::Null;
    let data = json!({
        "guild_id": "9",
        "users": [user("2", "ada"), eve, user("4", "sly")],
        "updated_members": [
            { "user_id": "2", "roles": [], "joined_at": "2020-01-01", "banner": "own" },
        ],
    });
    let sent = json!({ "op": 0, "t": "PASSIVE_UPDATE_V2", "s": 1, "d": data }).to_string();
    let shown = running.view_server_message(&sent).await.unwrap();
    let shown: Value = serde_json::from_str(&shown).unwrap();
    let users = &shown["d"]["users"];
    let cat = users[0]["avatar"].as_str().unwrap();
    assert!(cat.starts_with("dec0dec0") && cat.len() == 32, "{cat}");
    // Ada has no banner to speak of, and none is made up for her.
    assert!(users[0].get("banner").is_none());
    assert_eq!(users[1]["avatar"], Value::Null);
    let banner = users[1]["banner"].as_str().unwrap();
    assert_ne!(banner, cat);
    // A picture the manifest does not list is not shown.
    assert_eq!(users[2]["avatar"], "real");
    assert_eq!(shown["d"]["updated_members"][0]["avatar"], cat);
    assert_eq!(shown["d"]["updated_members"][0]["banner"], Value::Null);

    let cdn = "cdn.discordapp.com";
    for (uri, content) in [
        (format!("/avatars/2/{cat}.webp?size=80"), PNG),
        (format!("/guilds/9/users/2/avatars/{cat}.png"), PNG),
        (format!("/banners/3/{banner}.webp"), BANNER),
    ] {
        let served = answer(&running, cdn, &uri).await.unwrap();
        assert_eq!((served.status, served.body.as_slice()), (200, content));
        assert_eq!(served.headers["content-type"], "image/png");
    }
    let gone = format!("/avatars/2/dec0dec0{}.webp", "0".repeat(24));
    assert_eq!(answer(&running, cdn, &gone).await.unwrap().status, 404);
    assert!(answer(&running, cdn, "/avatars/2/real.webp")
        .await
        .is_none());
    // A file someone named like a picture is Discord's to answer.
    for uri in [
        format!("/attachments/1/2/{cat}.png"),
        "/attachments/1/2/dec0dec0.zip".to_string(),
        "/avatars/2/dec0dec0.zip".to_string(),
    ] {
        assert!(answer(&running, cdn, &uri).await.is_none(), "{uri}");
    }
    let elsewhere = format!("/avatars/2/{cat}.webp");
    assert!(answer(&running, "discord.com", &elsewhere).await.is_none());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_pictures_reach_both_places_a_profile_says_the_banner() {
    let folder = tempfile::tempdir().unwrap();
    let running =
        PluginProxyInterceptor::from_plugins(vec![(plugin(folder.path()), Default::default())])
            .await
            .unwrap();

    let profile = json!({
        "user": { "id": "3", "username": "eve", "global_name": null, "avatar": null,
                  "banner": "real" },
        "user_profile": { "bio": "", "banner": "real" },
    });
    let answer = RestResponse {
        status: 200,
        reason: "OK".to_string(),
        headers: Default::default(),
        body: profile.to_string().into_bytes(),
    };
    let request = asked("discord.com", "/api/v9/users/3/profile");
    let RestResponseAction::Modify(changed) = running.on_rest_response(&request, answer).await
    else {
        panic!("the profile was left as it was");
    };
    let shown: Value = serde_json::from_slice(&changed.body).unwrap();
    let banner = shown["user"]["banner"].as_str().unwrap();
    assert!(banner.starts_with("dec0dec0"), "{banner}");
    assert_eq!(shown["user_profile"]["banner"], banner);
    // What a profile does not hold is not made up.
    assert!(shown.get("guild_member_profile").is_none());
}
