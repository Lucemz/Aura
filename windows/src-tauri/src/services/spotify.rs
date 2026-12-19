use std::fs;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{oneshot, Mutex, Semaphore};
use url::Url;

use crate::core::config::{self, spotify as sp_cfg, WINDOWS_EDGE_USER_AGENT};
use crate::core::crypto;

#[derive(Default)]
pub struct SpotifyServiceState {
    pub inner: Mutex<SpotifyInner>,
}

#[derive(Default)]
pub struct SpotifyInner {
    pub access_token: Option<String>,
    pub refresh_token: Option<String>,
    pub active_cancel: Option<oneshot::Sender<()>>,
    pub oauth_generation: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredToken {
    #[serde(rename = "accessToken")]
    access_token: String,
    #[serde(rename = "refreshToken")]
    refresh_token: String,
    #[serde(rename = "expiresAt")]
    expires_at: f64,
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

async fn save_token_data(
    state: &Arc<SpotifyServiceState>,
    access_token: &str,
    refresh_token: Option<&str>,
    expires_in_secs: f64,
) {
    let refresh_val = {
        let mut guard = state.inner.lock().await;
        guard.access_token = Some(access_token.to_string());
        if let Some(r) = refresh_token {
            if !r.is_empty() {
                guard.refresh_token = Some(r.to_string());
            }
        }
        guard.refresh_token.clone().unwrap_or_default()
    };

    let payload = StoredToken {
        access_token: access_token.to_string(),
        refresh_token: refresh_val,
        expires_at: now_ms() + expires_in_secs * 1000.0,
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&payload) {
        config::write_secure_file(&config::spotify_token_file(), &bytes);
    }
}

async fn refresh_spotify_token(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    refresh: &str,
) -> Option<String> {
    let params = [
        ("client_id", sp_cfg::CLIENT_ID),
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh),
    ];

    let resp = client
        .post("https://accounts.spotify.com/api/token")
        .header("User-Agent", WINDOWS_EDGE_USER_AGENT)
        .form(&params)
        .send()
        .await
        .ok()?;

    if !resp.status().is_success() {
        return None;
    }

    let json: Value = resp.json().await.ok()?;
    let new_token = json.get("access_token")?.as_str()?.to_string();
    let new_refresh = json
        .get("refresh_token")
        .and_then(|v| v.as_str())
        .unwrap_or(refresh);
    let expires_in = json
        .get("expires_in")
        .and_then(|v| v.as_f64())
        .unwrap_or(3600.0);

    save_token_data(state, &new_token, Some(new_refresh), expires_in).await;
    Some(new_token)
}

pub async fn get_valid_token(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
) -> Option<String> {
    if let Ok(bytes) = fs::read(config::spotify_token_file()) {
        if let Ok(stored) = serde_json::from_slice::<StoredToken>(&bytes) {
            {
                let mut guard = state.inner.lock().await;
                guard.access_token = Some(stored.access_token.clone());
                if !stored.refresh_token.is_empty() {
                    guard.refresh_token = Some(stored.refresh_token.clone());
                }
            }
            if !stored.access_token.is_empty() && now_ms() < (stored.expires_at - 60_000.0) {
                return Some(stored.access_token);
            }
            if !stored.refresh_token.is_empty() {
                if let Some(refreshed) =
                    refresh_spotify_token(client, state, &stored.refresh_token).await
                {
                    return Some(refreshed);
                }
            }
        }
    }

    let guard = state.inner.lock().await;
    guard.access_token.clone()
}

pub async fn query_pathfinder(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    token: &str,
    operation_name: &str,
    sha256_hash: &str,
    variables: Value,
    retried: bool,
) -> Option<Value> {
    let body = json!({
        "variables": variables,
        "operationName": operation_name,
        "extensions": {
            "persistedQuery": {
                "version": 1,
                "sha256Hash": sha256_hash
            }
        }
    });

    let resp = client
        .post("https://api-partner.spotify.com/pathfinder/v1/query")
        .header("Authorization", format!("Bearer {token}"))
        .header("Content-Type", "application/json")
        .header("User-Agent", WINDOWS_EDGE_USER_AGENT)
        .json(&body)
        .send()
        .await
        .ok()?;

    if resp.status().as_u16() == 401 && !retried {
        let refresh = {
            let guard = state.inner.lock().await;
            guard.refresh_token.clone()
        };
        if let Some(r) = refresh {
            if let Some(new_token) = refresh_spotify_token(client, state, &r).await {
                return Box::pin(query_pathfinder(
                    client,
                    state,
                    &new_token,
                    operation_name,
                    sha256_hash,
                    variables,
                    true,
                ))
                .await;
            }
        }
        return None;
    }

    if !resp.status().is_success() {
        return None;
    }

    resp.json::<Value>().await.ok()
}

async fn fetch_paged_items<F, Fut>(offsets: Vec<usize>, fetch_page: F) -> Vec<Value>
where
    F: Fn(usize) -> Fut + Send + Sync,
    Fut: std::future::Future<Output = Vec<Value>> + Send,
{
    if offsets.is_empty() {
        return Vec::new();
    }

    let semaphore = Arc::new(Semaphore::new(6));
    let mut handles = Vec::with_capacity(offsets.len());

    for off in offsets {
        let sem = semaphore.clone();
        let fut = fetch_page(off);
        handles.push(async move {
            let _permit = sem.acquire_owned().await.ok();
            (off, fut.await)
        });
    }

    let mut results = futures_util::future::join_all(handles).await;
    results.sort_by_key(|(off, _)| *off);

    let mut merged = Vec::new();
    for (_, items) in results {
        merged.extend(items);
    }
    merged
}

pub async fn fetch_user_library(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    explicit_token: Option<&str>,
) -> Value {
    let active_token = match explicit_token {
        Some(t) => t.to_string(),
        None => match get_valid_token(client, state).await {
            Some(t) => t,
            None => {
                return json!({
                    "ok": false,
                    "likedSongs": [],
                    "playlists": [],
                    "albums": []
                });
            }
        },
    };

    let (prof_res, first_tracks_page) = tokio::join!(
        query_pathfinder(
            client,
            state,
            &active_token,
            "profileAttributes",
            sp_cfg::graphql_hashes::PROFILE_ATTRIBUTES,
            json!({}),
            false
        ),
        query_pathfinder(
            client,
            state,
            &active_token,
            "fetchLibraryTracks",
            sp_cfg::graphql_hashes::FETCH_LIBRARY_TRACKS,
            json!({ "offset": 0, "limit": 100 }),
            false
        )
    );

    let is_es = config::is_spanish_system();
    let prof_data = prof_res
        .as_ref()
        .and_then(|v| v.pointer("/data/me/profile"));

    let name = prof_data
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(if is_es { "Usuario Spotify" } else { "Spotify User" })
        .to_string();

    let username = prof_data
        .and_then(|p| p.get("username"))
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .unwrap_or_else(|| {
            prof_data
                .and_then(|p| p.get("uri"))
                .and_then(|v| v.as_str())
                .and_then(|u| u.rsplit(':').next())
                .unwrap_or("")
                .to_string()
        });

    let avatar_url = prof_data
        .and_then(|p| p.pointer("/avatar/sources/0/url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let tracks_container = first_tracks_page
        .as_ref()
        .and_then(|v| v.pointer("/data/me/library/tracks"));

    let first_items = tracks_container
        .and_then(|c| c.get("items"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let total_liked = tracks_container
        .and_then(|c| c.get("totalCount"))
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(first_items.len());

    let mut all_track_items = first_items;
    if total_liked > 100 {
        let offsets: Vec<usize> = (100..total_liked).step_by(100).collect();
        let extra = fetch_paged_items(offsets, |off| {
            let tok = active_token.clone();
            async move {
                let page = query_pathfinder(
                    client,
                    state,
                    &tok,
                    "fetchLibraryTracks",
                    sp_cfg::graphql_hashes::FETCH_LIBRARY_TRACKS,
                    json!({ "offset": off, "limit": 100 }),
                    false,
                )
                .await;
                page.and_then(|p| {
                    p.pointer("/data/me/library/tracks/items")
                        .and_then(|v| v.as_array())
                        .cloned()
                })
                .unwrap_or_default()
            }
        })
        .await;
        all_track_items.extend(extra);
    }

    let mut liked_songs = Vec::new();
    for (idx, item) in all_track_items.iter().enumerate() {
        let Some(track_obj) = item.get("track") else {
            continue;
        };
        let Some(t_data) = track_obj.get("data") else {
            continue;
        };
        let Some(track_title) = t_data.get("name").and_then(|v| v.as_str()) else {
            continue;
        };

        let artists: String = t_data
            .pointer("/artists/items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.pointer("/profile/name").and_then(|v| v.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();

        let album_obj = t_data.get("albumOfTrack");
        let album_name = album_obj
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let cover_url = album_obj
            .and_then(|a| a.pointer("/coverArt/sources/0/url"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let uri = track_obj
            .get("_uri")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("sp-liked-{idx}"));

        liked_songs.push(json!({
            "id": uri,
            "title": track_title,
            "artist": if artists.is_empty() { if is_es { "Artista" } else { "Artist" } } else { &artists },
            "album": album_name,
            "thumbnail": cover_url
        }));
    }

    let mut playlists = Vec::new();
    if !username.is_empty() {
        let encoded_user: String = url::form_urlencoded::byte_serialize(username.as_bytes()).collect();
        let root_url = format!(
            "https://spclient.wg.spotify.com/playlist/v2/user/{encoded_user}/rootlist?decorate=revision,length,attributes,timestamp,owner"
        );
        if let Ok(resp) = client
            .get(&root_url)
            .header("Authorization", format!("Bearer {active_token}"))
            .header("Accept", "application/json")
            .header("User-Agent", WINDOWS_EDGE_USER_AGENT)
            .send()
            .await
        {
            if let Ok(root_json) = resp.json::<Value>().await {
                if let Some(contents) = root_json.get("contents") {
                    let raw_items = contents
                        .get("items")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    let meta_items = contents
                        .get("metaItems")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();

                    let mut user_created = Vec::new();
                    let mut others = Vec::new();

                    for (i, raw_item) in raw_items.iter().enumerate() {
                        let Some(uri) = raw_item.get("uri").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        if !uri.starts_with("spotify:playlist:") {
                            continue;
                        }
                        let pl_id = uri.rsplit(':').next().unwrap_or("");
                        let meta = meta_items.get(i).unwrap_or(&Value::Null);
                        let attrs = meta.get("attributes").unwrap_or(&Value::Null);
                        let Some(title) = attrs
                            .get("name")
                            .and_then(|v| v.as_str())
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                        else {
                            continue;
                        };

                        let pic_sizes = attrs
                            .get("pictureSize")
                            .and_then(|v| v.as_array())
                            .cloned()
                            .unwrap_or_default();
                        let thumb_url = pic_sizes
                            .iter()
                            .find(|p| p.get("targetName").and_then(|v| v.as_str()) == Some("default"))
                            .and_then(|p| p.get("url").and_then(|v| v.as_str()))
                            .or_else(|| {
                                pic_sizes
                                    .first()
                                    .and_then(|p| p.get("url").and_then(|v| v.as_str()))
                            })
                            .unwrap_or("");

                        let is_mine =
                            meta.get("ownerUsername").and_then(|v| v.as_str()) == Some(username.as_str());
                        let track_count = meta.get("length").and_then(|v| v.as_u64()).unwrap_or(0);

                        let desc = if is_es {
                            if is_mine { "Creada por ti" } else { "Playlist guardada" }
                        } else if is_mine {
                            "Created by you"
                        } else {
                            "Saved playlist"
                        };

                        let pl_obj = json!({
                            "id": pl_id,
                            "provider": "spotify",
                            "title": title,
                            "description": desc,
                            "isOwner": is_mine,
                            "trackCount": track_count,
                            "thumbnail": thumb_url
                        });

                        if is_mine {
                            user_created.push(pl_obj);
                        } else {
                            others.push(pl_obj);
                        }
                    }

                    playlists.extend(user_created);
                    playlists.extend(others);
                }
            }
        }
    }

    json!({
        "ok": !liked_songs.is_empty() || !playlists.is_empty(),
        "profile": {
            "name": name,
            "avatar": avatar_url
        },
        "totalLiked": liked_songs.len(),
        "likedSongs": liked_songs,
        "playlists": playlists,
        "albums": []
    })
}

pub async fn fetch_playlist_tracks(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    playlist_id: &str,
) -> Vec<Value> {
    fetch_playlist_with_metadata(client, state, playlist_id)
        .await
        .2
}

async fn fetch_playlist_with_metadata(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    playlist_id: &str,
) -> (Option<String>, Option<String>, Vec<Value>) {
    let Some(active_token) = get_valid_token(client, state).await else {
        return (None, None, Vec::new());
    };

    let uri = if playlist_id.starts_with("spotify:playlist:") {
        playlist_id.to_string()
    } else {
        format!("spotify:playlist:{playlist_id}")
    };

    let first_res = query_pathfinder(
        client,
        state,
        &active_token,
        "fetchPlaylist",
        sp_cfg::graphql_hashes::FETCH_PLAYLIST,
        json!({
            "uri": uri,
            "offset": 0,
            "limit": 100,
            "enableWatchFeedEntrypoint": false
        }),
        false,
    )
    .await;

    let playlist_v2 = first_res
        .as_ref()
        .and_then(|v| v.pointer("/data/playlistV2"));

    let pl_title = playlist_v2
        .and_then(|p| p.get("name"))
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let pl_thumb = playlist_v2
        .and_then(|p| p.pointer("/images/items/0/sources/0/url"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .filter(|s| !s.is_empty());

    let content = playlist_v2.and_then(|p| p.get("content"));
    let total_count = content
        .and_then(|c| c.get("totalCount"))
        .and_then(|v| v.as_u64())
        .map(|v| v as usize)
        .unwrap_or(0);
    let mut all_items = content
        .and_then(|c| c.get("items"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    if total_count > 100 {
        let offsets: Vec<usize> = (100..total_count).step_by(100).collect();
        let extra = fetch_paged_items(offsets, |off| {
            let tok = active_token.clone();
            let u = uri.clone();
            async move {
                let page = query_pathfinder(
                    client,
                    state,
                    &tok,
                    "fetchPlaylist",
                    sp_cfg::graphql_hashes::FETCH_PLAYLIST,
                    json!({
                        "uri": u,
                        "offset": off,
                        "limit": 100,
                        "enableWatchFeedEntrypoint": false
                    }),
                    false,
                )
                .await;
                page.and_then(|p| {
                    p.pointer("/data/playlistV2/content/items")
                        .and_then(|v| v.as_array())
                        .cloned()
                })
                .unwrap_or_default()
            }
        })
        .await;
        all_items.extend(extra);
    }

    let is_es = config::is_spanish_system();
    let mut tracks = Vec::new();
    for it in all_items {
        let Some(t_data) = it.pointer("/itemV2/data") else {
            continue;
        };
        let Some(title) = t_data.get("name").and_then(|v| v.as_str()) else {
            continue;
        };

        let artists: String = t_data
            .pointer("/artists/items")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.pointer("/profile/name").and_then(|v| v.as_str()))
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();

        let album_obj = t_data.get("albumOfTrack");
        let album_name = album_obj
            .and_then(|a| a.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let cover_url = album_obj
            .and_then(|a| a.pointer("/coverArt/sources/0/url"))
            .and_then(|v| v.as_str())
            .unwrap_or("");

        tracks.push(json!({
            "title": title,
            "artist": if artists.is_empty() { if is_es { "Artista" } else { "Artist" } } else { &artists },
            "album": album_name,
            "thumbnail": cover_url
        }));
    }

    (pl_title, pl_thumb, tracks)
}

pub fn extract_spotify_type_and_id(raw_url: &str) -> Option<(String, String)> {
    let re = Regex::new(r"(playlist|album|track)/([a-zA-Z0-9]+)").ok()?;
    let caps = re.captures(raw_url.trim())?;
    Some((caps.get(1)?.as_str().to_string(), caps.get(2)?.as_str().to_string()))
}

pub fn parse_spotify_embed_html(html: &str, entity_type: &str, is_es: bool) -> Option<Value> {
    let re = Regex::new(r#"(?s)<script id="__NEXT_DATA__" type="application/json">(.*?)</script>"#)
        .ok()?;
    let caps = re.captures(html)?;
    let json_text = caps.get(1)?.as_str();
    let root: Value = serde_json::from_str(json_text).ok()?;
    let entity = root.pointer("/props/pageProps/state/data/entity")?;

    let title = entity
        .get("name")
        .or_else(|| entity.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("Spotify Playlist")
        .to_string();

    let thumb = entity
        .pointer("/coverArt/sources/0/url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let default_artist = if is_es { "Artista" } else { "Artist" };
    let mut tracks = Vec::new();

    if let Some(track_list) = entity.get("trackList").and_then(|v| v.as_array()) {
        for item in track_list {
            let Some(track_title) = item
                .get("title")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let artist = item
                .get("subtitle")
                .and_then(|v| v.as_str())
                .unwrap_or(default_artist);
            tracks.push(json!({
                "title": track_title,
                "artist": artist,
                "album": title,
                "thumbnail": thumb
            }));
        }
    }

    if tracks.is_empty() && entity_type == "track" {
        if let Some(single_title) = entity
            .get("name")
            .or_else(|| entity.get("title"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            let artist_names: String = entity
                .get("artists")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a.get("name").and_then(|v| v.as_str()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let artist = if artist_names.is_empty() {
                entity
                    .get("subtitle")
                    .and_then(|v| v.as_str())
                    .unwrap_or(default_artist)
                    .to_string()
            } else {
                artist_names
            };
            tracks.push(json!({
                "title": single_title,
                "artist": artist,
                "album": "",
                "thumbnail": thumb
            }));
        }
    }

    if tracks.is_empty() {
        return None;
    }

    Some(json!({
        "ok": true,
        "provider": "spotify",
        "title": title,
        "thumbnail": thumb,
        "tracks": tracks
    }))
}

pub async fn parse_public_spotify_url(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    raw_url: &str,
) -> Value {
    let is_es = config::is_spanish_system();
    let Some((entity_type, id)) = extract_spotify_type_and_id(raw_url) else {
        return json!({
            "ok": false,
            "error": if is_es {
                "Ingresa un enlace válido de Spotify (playlist, álbum o canción)."
            } else {
                "Enter a valid Spotify link (playlist, album, or track)."
            }
        });
    };

    if entity_type == "playlist" {
        let (pl_title, pl_thumb, tracks) =
            fetch_playlist_with_metadata(client, state, &id).await;
        if !tracks.is_empty() {
            let fallback_thumb = tracks
                .first()
                .and_then(|t| t.get("thumbnail"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            return json!({
                "ok": true,
                "provider": "spotify",
                "title": pl_title.unwrap_or_else(|| "Spotify Playlist".to_string()),
                "thumbnail": pl_thumb.unwrap_or(fallback_thumb),
                "tracks": tracks
            });
        }
    }

    let embed_url = format!("https://open.spotify.com/embed/{entity_type}/{id}");
    let Ok(resp) = client
        .get(&embed_url)
        .header("User-Agent", WINDOWS_EDGE_USER_AGENT)
        .timeout(Duration::from_secs(15))
        .send()
        .await
    else {
        return json!({
            "ok": false,
            "error": if is_es {
                "No se pudo leer ese enlace público de Spotify."
            } else {
                "Could not load that public Spotify link."
            }
        });
    };

    if !resp.status().is_success() {
        return json!({
            "ok": false,
            "error": if is_es {
                "No se pudo leer ese enlace público de Spotify."
            } else {
                "Could not load that public Spotify link."
            }
        });
    }

    let Ok(html) = resp.text().await else {
        return json!({
            "ok": false,
            "error": if is_es {
                "No se pudo leer ese enlace público de Spotify."
            } else {
                "Could not load that public Spotify link."
            }
        });
    };

    parse_spotify_embed_html(&html, &entity_type, is_es).unwrap_or_else(|| {
        json!({
            "ok": false,
            "error": if is_es {
                "No se encontraron canciones en ese enlace de Spotify."
            } else {
                "No tracks found in that Spotify link."
            }
        })
    })
}

pub async fn connect_oauth(
    client: &reqwest::Client,
    state: &Arc<SpotifyServiceState>,
    force_reauth: bool,
) -> Value {
    let is_es = config::is_spanish_system();

    if !force_reauth {
        let cached = fetch_user_library(client, state, None).await;
        if cached.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            return cached;
        }
    }

    let (cancel_tx, mut cancel_rx) = oneshot::channel::<()>();
    {
        let mut guard = state.inner.lock().await;
        guard.oauth_generation = guard.oauth_generation.wrapping_add(1);
        if let Some(prev_cancel) = guard.active_cancel.take() {
            let _ = prev_cancel.send(());
        }
        guard.active_cancel = Some(cancel_tx);
    }

    // Small pause so an OS socket closing from a superseded attempt releases port 8898
    tokio::time::sleep(Duration::from_millis(80)).await;

    let listener = match TcpListener::bind(("127.0.0.1", sp_cfg::CALLBACK_PORT)).await {
        Ok(l) => l,
        Err(_) => {
            return json!({
                "ok": false,
                "error": if is_es {
                    "No se pudo abrir el puerto local 8898 para Spotify OAuth."
                } else {
                    "Could not open local port 8898 for Spotify OAuth."
                }
            });
        }
    };

    let (verifier, challenge) = crypto::generate_pkce_pair();
    let expected_state = crypto::random_hex(16);

    let mut auth_url = Url::parse("https://accounts.spotify.com/authorize").expect("valid auth URL");
    auth_url
        .query_pairs_mut()
        .append_pair("client_id", sp_cfg::CLIENT_ID)
        .append_pair("response_type", "code")
        .append_pair("redirect_uri", sp_cfg::REDIRECT_URI)
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &challenge)
        .append_pair("scope", sp_cfg::SCOPES)
        .append_pair("state", &expected_state);

    let _ = open::that(auth_url.as_str());

    let deadline = tokio::time::sleep(Duration::from_secs(120));
    tokio::pin!(deadline);

    let code_result: Result<String, Value> = loop {
        tokio::select! {
            _ = &mut cancel_rx => {
                break Err(json!({
                    "ok": false,
                    "error": if is_es {
                        "Inicio de sesión anterior cancelado."
                    } else {
                        "Previous OAuth session cancelled."
                    }
                }));
            }
            _ = &mut deadline => {
                break Err(json!({
                    "ok": false,
                    "error": if is_es {
                        "Tiempo de espera agotado para Spotify OAuth."
                    } else {
                        "Spotify OAuth timed out."
                    }
                }));
            }
            accept_res = listener.accept() => {
                let Ok((mut socket, _)) = accept_res else {
                    continue;
                };
                let mut buf = [0u8; 8192];
                let Ok(n) = socket.read(&mut buf).await else {
                    continue;
                };
                let req_str = String::from_utf8_lossy(&buf[..n]);
                let first_line = req_str.lines().next().unwrap_or("");
                let path_and_query = first_line.split_whitespace().nth(1).unwrap_or("");

                if !path_and_query.starts_with("/login") {
                    let _ = socket.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").await;
                    continue;
                }

                let parsed = Url::parse(&format!("http://127.0.0.1:8898{path_and_query}"));
                let mut code_opt = None;
                let mut returned_state = None;
                if let Ok(u) = parsed {
                    for (k, v) in u.query_pairs() {
                        if k == "code" {
                            code_opt = Some(v.into_owned());
                        } else if k == "state" {
                            returned_state = Some(v.into_owned());
                        }
                    }
                }

                if returned_state.as_deref() != Some(expected_state.as_str()) {
                    let _ = socket.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n").await;
                    break Err(json!({
                        "ok": false,
                        "error": if is_es {
                            "Error de seguridad (state inválido) en Spotify OAuth."
                        } else {
                            "Spotify OAuth state mismatch (CSRF check failed)."
                        }
                    }));
                }

                let html = r#"<html><body style="background:#121212;color:#fff;font-family:'Segoe UI',sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;"><div style="text-align:center;padding:36px;background:#181818;border-radius:20px;border:1px solid #1DB954;"><h2 style="color:#1DB954;margin:0 0 8px 0;">✓ Spotify permissions granted!</h2><p style="color:#aaa;font-size:14px;margin:0;">You can now return to Aura Music. This tab will close automatically.</p><script>setTimeout(() => window.close(), 1000);</script></div></body></html>"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = socket.write_all(resp.as_bytes()).await;

                match code_opt {
                    Some(c) if !c.is_empty() => break Ok(c),
                    _ => break Err(json!({
                        "ok": false,
                        "error": if is_es { "Autorización cancelada." } else { "Authorization cancelled." }
                    })),
                }
            }
        }
    };

    drop(listener);
    {
        let mut guard = state.inner.lock().await;
        guard.active_cancel = None;
    }

    let code = match code_result {
        Ok(c) => c,
        Err(err_json) => return err_json,
    };

    let form = [
        ("client_id", sp_cfg::CLIENT_ID),
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", sp_cfg::REDIRECT_URI),
        ("code_verifier", verifier.as_str()),
    ];

    let Ok(token_resp) = client
        .post("https://accounts.spotify.com/api/token")
        .header("User-Agent", WINDOWS_EDGE_USER_AGENT)
        .form(&form)
        .send()
        .await
    else {
        return json!({
            "ok": false,
            "error": if is_es {
                "No se pudo canjear el código OAuth con Spotify."
            } else {
                "Could not exchange OAuth code with Spotify."
            }
        });
    };

    if let Ok(token_json) = token_resp.json::<Value>().await {
        if let Some(access_token) = token_json.get("access_token").and_then(|v| v.as_str()) {
            let refresh = token_json.get("refresh_token").and_then(|v| v.as_str());
            let expires_in = token_json
                .get("expires_in")
                .and_then(|v| v.as_f64())
                .unwrap_or(3600.0);
            save_token_data(state, access_token, refresh, expires_in).await;
            return fetch_user_library(client, state, Some(access_token)).await;
        }
    }

    json!({
        "ok": false,
        "error": if is_es {
            "No se pudo canjear el código OAuth con Spotify."
        } else {
            "Could not exchange OAuth code with Spotify."
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_spotify_playlist_and_track_ids() {
        assert_eq!(
            extract_spotify_type_and_id("https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=123"),
            Some(("playlist".to_string(), "37i9dQZF1DXcBWIGoYBM5M".to_string()))
        );
        assert_eq!(
            extract_spotify_type_and_id("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"),
            Some(("track".to_string(), "4uLU6hMCjMI75M1A2tKUQC".to_string()))
        );
        assert_eq!(extract_spotify_type_and_id("https://example.com/foo"), None);
    }

    #[test]
    fn parses_embed_next_data_payload() {
        let html = r#"
        <html><body>
        <script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Late Night Coding","coverArt":{"sources":[{"url":"https://img.test/cover.jpg"}]},"trackList":[{"title":"Midnight City","subtitle":"M83"},{"title":"Resonance","subtitle":"HOME"}]}}}}}}</script>
        </body></html>
        "#;
        let parsed = parse_spotify_embed_html(html, "playlist", false).expect("parsed");
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["title"], "Late Night Coding");
        assert_eq!(parsed["tracks"].as_array().unwrap().len(), 2);
        assert_eq!(parsed["tracks"][0]["artist"], "M83");
    }
}
