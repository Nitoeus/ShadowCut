//! Pictures of games from the shops of Steam and Microsoft, for games without
//! one on this computer. Only the name of the game or its number is sent.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use shadowcut_platform::{download, local_data_folder};
use slint::ComponentHandle;

use crate::app::{App, in_window};
use crate::clip_library::{Game, game_key};
use crate::clips_page;
use crate::ui::LookState;

const SHOP: &str = "store.steampowered.com";
/// Every server for the pictures of the shop has a name in here.
const PICTURES: &str = ".steamstatic.com";
/// Knows games that are not on Steam, such as those of Riot Games.
const OTHER_SHOP: &str = "displaycatalog.mp.microsoft.com";
const OTHER_PICTURES: &str = "store-images.s-microsoft.com";
/// What the other shop calls its pictures, the best one for a folder first.
const PURPOSES: [&str; 4] = ["TitledHeroArt", "SuperHeroArt", "BoxArt", "Poster"];
const LARGEST_ANSWER: usize = 1_000_000;
const LARGEST_PICTURE: usize = 5_000_000;
/// After this time, a game without a picture is looked for again.
const ASK_AGAIN: Duration = Duration::from_secs(30 * 24 * 60 * 60);

/// The games that were already looked for since the start.
#[derive(Default)]
pub struct Asked(RefCell<HashSet<String>>);

struct Search {
    key: String,
    title: String,
    steam: Option<u32>,
}

/// The picture that was downloaded for a game.
pub fn known(key: &str) -> Option<PathBuf> {
    Some(picture_file(key)).filter(|path| path.is_file())
}

/// Looks for missing pictures, unless the user does not want that. The page is
/// shown again when there are new ones.
pub fn look_up(app: &App, games: &[Game]) {
    if !app.ui.global::<LookState>().get_online_pictures() {
        return;
    }
    let mut asked = app.clips.asked.0.borrow_mut();
    let searches: Vec<Search> = games
        .iter()
        .filter(|game| game.cover.is_none() && game.is_real)
        .filter(|game| asked.insert(game.key.clone()))
        .map(|game| Search {
            key: game.key.clone(),
            title: game.title.clone(),
            steam: game.steam,
        })
        .collect();
    if searches.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        // Without internet, the next start tries again. Nobody waits for this,
        // so it is not worth a message.
        let found = searches.iter().filter(|search| {
            !was_missing(&missing_file(&search.key)) && find(search).unwrap_or(false)
        });
        if found.count() > 0 {
            in_window(clips_page::covers_changed);
        }
    });
}

/// Returns whether there is a picture now.
fn find(search: &Search) -> Result<bool> {
    let id = match search.steam {
        Some(id) => Some(id),
        None => number_of(search)?,
    };
    let address = match id {
        Some(id) => address_of(id)?,
        None => None,
    };
    let address = match address {
        Some(address) => Some(address),
        None => other_address_of(search)?,
    };
    let Some(address) = address else {
        write(&missing_file(&search.key), &[])?;
        return Ok(false);
    };
    let (host, path) = split_address(&address).context("the picture is somewhere else")?;
    let picture = download(host, path, LARGEST_PICTURE)?;
    ensure!(picture.starts_with(&[0xFF, 0xD8]), "not a JPEG picture");
    write(&picture_file(&search.key), &picture)?;
    Ok(true)
}

fn number_of(search: &Search) -> Result<Option<u32>> {
    let term = encode(&search.title);
    let path = format!("/api/storesearch/?term={term}&l=english&cc=US");
    let answer = serde_json::from_slice(&download(SHOP, &path, LARGEST_ANSWER)?)?;
    Ok(same_game(&answer, &search.key))
}

/// The number of the game with exactly this name. A similar one would show the
/// picture of another game.
fn same_game(answer: &Value, key: &str) -> Option<u32> {
    let mut items = answer["items"].as_array()?.iter();
    let same = items.find(|item| {
        let name = item["name"].as_str();
        name.is_some_and(|name| game_key(name) == key)
    })?;
    same["id"].as_u64()?.try_into().ok()
}

fn address_of(id: u32) -> Result<Option<String>> {
    let path = format!("/api/appdetails?appids={id}&filters=basic");
    let answer = serde_json::from_slice(&download(SHOP, &path, LARGEST_ANSWER)?)?;
    Ok(picture_address(&answer, id))
}

fn picture_address(answer: &Value, id: u32) -> Option<String> {
    let address = &answer[id.to_string()]["data"]["header_image"];
    address.as_str().map(str::to_owned)
}

/// Asks the other shop for the game with exactly this name.
fn other_address_of(search: &Search) -> Result<Option<String>> {
    let query = encode(&search.title);
    let path = format!(
        "/v7.0/productFamilies/autosuggest?market=US&languages=en-US&productFamilyNames=Games&query={query}"
    );
    let answer = serde_json::from_slice(&download(OTHER_SHOP, &path, LARGEST_ANSWER)?)?;
    let Some(product) = same_product(&answer, &search.key) else {
        return Ok(None);
    };
    let product = encode(&product);
    let path = format!("/v7.0/products/{product}?market=US&languages=en-US");
    let answer = serde_json::from_slice(&download(OTHER_SHOP, &path, LARGEST_ANSWER)?)?;
    Ok(product_picture(&answer))
}

fn same_product(answer: &Value, key: &str) -> Option<String> {
    let families = answer["Results"].as_array()?.iter();
    let mut products = families
        .filter_map(|family| family["Products"].as_array())
        .flatten();
    let same = products.find(|product| {
        let title = product["Title"].as_str();
        title.is_some_and(|title| game_key(title) == key)
    })?;
    same["ProductId"].as_str().map(str::to_owned)
}

fn product_picture(answer: &Value) -> Option<String> {
    let images = answer["Product"]["LocalizedProperties"][0]["Images"].as_array()?;
    let image = PURPOSES.iter().find_map(|purpose| {
        images
            .iter()
            .find(|image| image["ImagePurpose"].as_str() == Some(purpose))
    })?;
    // Their addresses leave out the protocol. The originals are huge.
    let address = image["Uri"].as_str()?;
    Some(format!("https:{address}?w=960&format=jpg"))
}

/// The server and the path of an address, if it belongs to one of the shops.
fn split_address(address: &str) -> Option<(&str, &str)> {
    let address = address.strip_prefix("https://")?;
    let (host, path) = address.split_at(address.find('/')?);
    (host.ends_with(PICTURES) || host == OTHER_PICTURES).then_some((host, path))
}

/// Makes a name safe for an address.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect()
}

fn was_missing(file: &Path) -> bool {
    std::fs::metadata(file)
        .and_then(|metadata| metadata.modified())
        .is_ok_and(|time| time.elapsed().is_ok_and(|age| age < ASK_AGAIN))
}

fn write(file: &Path, data: &[u8]) -> Result<()> {
    std::fs::create_dir_all(folder())?;
    // A half written picture must never be found.
    let unfinished = file.with_extension("part");
    std::fs::write(&unfinished, data)?;
    Ok(std::fs::rename(unfinished, file)?)
}

fn picture_file(key: &str) -> PathBuf {
    folder().join(format!("{key}.jpg"))
}

fn missing_file(key: &str) -> PathBuf {
    // Files that end with "none" are from when only Steam was asked.
    folder().join(format!("{key}.missing"))
}

fn folder() -> PathBuf {
    local_data_folder().join("game-pictures")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_the_same_game() {
        let answer = serde_json::json!({ "items": [
            { "name": "ELDEN RING NIGHTREIGN", "id": 1 },
            { "name": "ELDEN RING™", "id": 2 },
        ]});
        assert_eq!(same_game(&answer, "eldenring"), Some(2));
        assert_eq!(same_game(&answer, "elden"), None);
        assert_eq!(same_game(&serde_json::json!({}), "eldenring"), None);
    }

    #[test]
    fn takes_pictures_only_from_the_shop() {
        let address = "https://shared.akamai.steamstatic.com/a/header.jpg?t=1";
        let expected = ("shared.akamai.steamstatic.com", "/a/header.jpg?t=1");
        assert_eq!(split_address(address), Some(expected));
        assert_eq!(split_address("https://example.com/header.jpg"), None);
        assert_eq!(split_address("http://a.steamstatic.com/header.jpg"), None);
        assert_eq!(split_address("https://evilsteamstatic.com/a.jpg"), None);
    }

    #[test]
    fn finds_games_in_the_other_shop() {
        let answer = serde_json::json!({ "Results": [
            { "Products": [{ "Title": "VALORANT PC", "ProductId": "A" }] },
            { "Products": [{ "Title": "VALORANT", "ProductId": "B" }] },
        ]});
        assert_eq!(same_product(&answer, "valorant").as_deref(), Some("B"));
        assert_eq!(same_product(&answer, "valor"), None);

        let answer = serde_json::json!({ "Product": { "LocalizedProperties": [{ "Images": [
            { "ImagePurpose": "Poster", "Uri": "//store-images.s-microsoft.com/image/p" },
            { "ImagePurpose": "TitledHeroArt", "Uri": "//store-images.s-microsoft.com/image/h" },
        ]}]}});
        let address = product_picture(&answer).unwrap();
        let expected = ("store-images.s-microsoft.com", "/image/h?w=960&format=jpg");
        assert_eq!(split_address(&address), Some(expected));
        assert_eq!(product_picture(&serde_json::json!({})), None);
    }

    /// Needs the internet: `cargo test -p shadowcut -- --ignored other_shop`
    #[test]
    #[ignore = "needs the internet"]
    fn the_other_shop_still_answers() {
        let search = Search {
            key: "valorant".to_owned(),
            title: "VALORANT".to_owned(),
            steam: None,
        };
        let address = other_address_of(&search).unwrap().unwrap();
        let (host, path) = split_address(&address).unwrap();
        let picture = download(host, path, LARGEST_PICTURE).unwrap();
        assert!(picture.starts_with(&[0xFF, 0xD8]));
    }

    #[test]
    fn finds_the_address_and_encodes_names() {
        let answer = serde_json::json!({ "7": { "data": { "header_image": "https://a" } } });
        assert_eq!(picture_address(&answer, 7).as_deref(), Some("https://a"));
        assert_eq!(picture_address(&answer, 8), None);
        assert_eq!(encode("Baldur's Gate 3"), "Baldur%27s%20Gate%203");
    }
}
