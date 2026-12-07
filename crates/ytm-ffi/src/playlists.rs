use std::future::Future;

use futures_util::{stream, StreamExt, TryStreamExt};
use serde_json::{json, Value};
use ytm_rs::{model::{Card, Target}, ytm, ytmapi::Api};

// The library includes other people's saved playlists; the editable header distinguishes
// those from the account's own. Limit concurrency and preserve the library's order.
async fn editable<F, Fut>(cards: Vec<Card>, lookup: F) -> anyhow::Result<Vec<Card>>
where
    F: Fn(String) -> Fut,
    Fut: Future<Output = anyhow::Result<bool>>,
{
    stream::iter(cards.into_iter().filter_map(|card| match &card.target {
        Target::Playlist(id) if id.starts_with("PL") => Some((id.clone(), card)),
        _ => None,
    }))
    .map(|(id, card)| {
        let result = lookup(id);
        async move { Ok(if result.await? { Some(card) } else { None }) }
    })
    .buffered(8)
    .try_filter_map(|card| async move { Ok(card) })
    .try_collect()
    .await
}

pub async fn user_playlists(api: &Api) -> anyhow::Result<Vec<Card>> {
    anyhow::ensure!(api.account().is_some(), "sign in first");
    let epoch = api.epoch();
    let cards = ytm::saved_playlists(api).await?;
    let cards = editable(cards, |id| async move {
        Ok(ytm::playlist_start(api, &id, true, Some(0)).await?.0.owned)
    }).await?;
    anyhow::ensure!(api.epoch() == epoch, "The account changed. Please try again.");
    Ok(cards)
}

fn create_body(title: &str, description: &str, privacy: &str, video_ids: &[String]) -> anyhow::Result<Value> {
    let title: String = title.trim().chars().filter(|c| !matches!(c, '<' | '>')).collect();
    anyhow::ensure!(!title.trim().is_empty(), "Enter a playlist title");
    anyhow::ensure!(matches!(privacy, "PRIVATE" | "UNLISTED" | "PUBLIC"), "Invalid playlist privacy");
    anyhow::ensure!(video_ids.iter().all(|id| !id.trim().is_empty()), "Invalid video ID");
    Ok(json!({"title": title, "description": description, "privacyStatus": privacy, "videoIds": video_ids}))
}

fn created_id(value: &Value) -> anyhow::Result<String> {
    anyhow::ensure!(!value["status"].as_str().is_some_and(|s| !s.contains("SUCCEEDED")), "YouTube Music rejected the change");
    value["playlistId"].as_str().filter(|id| !id.is_empty()).map(str::to_owned).ok_or_else(|| anyhow::anyhow!("YouTube Music did not return a playlist"))
}

pub async fn create(api: &Api, title: &str, description: &str, privacy: &str, video_ids: &[String]) -> anyhow::Result<String> {
    let body = create_body(title, description, privacy, video_ids)?;
    created_id(&api.call_signed_in("playlist/create", body).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str) -> Card {
        Card { title: id.into(), subtitle: "2 songs".into(), thumbs: vec![], target: Target::Playlist(id.into()), round: false, links: vec![], album: None }
    }

    #[tokio::test]
    async fn only_editable_candidates_are_returned_in_order() {
        let result = editable(vec![card("PLone"), card("LM"), card("PLother"), card("PLtwo")], |id| async move { Ok(id != "PLother") }).await.unwrap();
        assert_eq!(result.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(), ["PLone", "PLtwo"]);
        assert_eq!(result[0].subtitle, "2 songs");
    }

    #[tokio::test]
    async fn lookup_failure_is_not_silently_an_empty_list() {
        assert!(editable(vec![card("PLone")], |_| async { anyhow::bail!("lookup failed") }).await.is_err());
    }

    #[test]
    fn create_request_keeps_description_privacy_and_videos() {
        for privacy in ["PRIVATE", "UNLISTED", "PUBLIC"] {
            let body = create_body(" <Mix> ", "description", privacy, &["song".into()]).unwrap();
            assert_eq!(body, json!({"title": "Mix", "description": "description", "privacyStatus": privacy, "videoIds": ["song"]}));
        }
        assert!(create_body(" <> ", "", "PRIVATE", &[]).is_err());
        assert!(create_body("Mix", "", "private", &[]).is_err());
        assert!(create_body("Mix", "", "PUBLIC", &[" ".into()]).is_err());
    }

    #[test]
    fn create_requires_a_successful_response_and_id() {
        assert_eq!(created_id(&json!({"status": "STATUS_SUCCEEDED", "playlistId": "PLnew"})).unwrap(), "PLnew");
        assert!(created_id(&json!({"status": "STATUS_FAILED", "playlistId": "PLnew"})).is_err());
        assert!(created_id(&json!({})).is_err());
        assert!(created_id(&json!({"playlistId": ""})).is_err());
    }
}
