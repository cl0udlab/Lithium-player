mod common;

use std::fs;
use std::path::Path;

use lithium_core::library::Library;
use lofty::config::WriteOptions;
use lofty::prelude::*;
use lofty::tag::{Tag, TagType};

fn song(
    path: &Path,
    title: &str,
    artist: &str,
    album: &str,
    number: u32,
    extra: &[(ItemKey, &str)],
) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, common::wav(8000, 1)).unwrap();
    let mut tag = Tag::new(TagType::Id3v2);
    tag.set_title(title.into());
    tag.set_artist(artist.into());
    tag.set_album(album.into());
    tag.set_track(number);
    for (key, value) in extra {
        assert!(tag.insert_text(*key, value.to_string()));
    }
    tag.save_to_path(path, WriteOptions::default()).unwrap();
}

#[test]
fn scans_updates_and_removes() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    song(&music.join("a/2.wav"), "第二首", "甲", "合輯", 2, &[]);
    song(
        &music.join("a/1.wav"),
        "第一首",
        "乙",
        "合輯",
        1,
        &[(ItemKey::ReplayGainTrackGain, "-6.50 dB")],
    );
    song(
        &music.join("b/1.wav"),
        "100%",
        "丙",
        "合輯",
        1,
        &[(ItemKey::AlbumArtist, "丙")],
    );
    fs::write(music.join("broken.flac"), b"not audio").unwrap();
    fs::write(music.join("a/1.lrc"), "[00:01.00]歌詞").unwrap();
    fs::write(music.join("a/cover.jpg"), b"jpeg").unwrap();

    let library = Library::open(&dir.path().join("library.db")).unwrap();
    let folder = music.to_string_lossy().into_owned();
    library.add_folder(&folder).unwrap();
    assert!(
        library
            .add_folder(&music.join("a").to_string_lossy())
            .is_err(),
        "不能重複加入子資料夾"
    );

    let report = library.scan(|_| {}).unwrap();
    assert_eq!((report.added, report.failed.len()), (3, 1));

    let albums = library.albums("", false, 50, 0).unwrap();
    assert_eq!(albums.total, 2, "合輯不拆散，同名的另一張也不混在一起");
    let compilation = albums.items.iter().find(|a| a.tracks == 2).unwrap();
    assert_eq!(compilation.artist, "多位演出者");
    let tracks = library.album_tracks(&compilation.key).unwrap();
    assert_eq!(
        tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        ["第一首", "第二首"]
    );
    assert_eq!(
        (tracks[0].sample_rate, tracks[0].bit_depth),
        (Some(8000), Some(16))
    );

    let first = tracks[0].id;
    assert_eq!(library.playback(first).unwrap().1.track_db, Some(-6.5));
    assert_eq!(
        library.lyrics(first).unwrap().as_deref(),
        Some("[00:01.00]歌詞")
    );
    assert_eq!(library.cover(first).unwrap().bytes, b"jpeg");
    assert_eq!(
        library.tracks("0%", 50, 0).unwrap().total,
        1,
        "% 是一般字元，不是萬用字元"
    );
    assert_eq!(library.tracks("乙", 50, 0).unwrap().total, 1);

    let again = library.scan(|_| {}).unwrap();
    assert_eq!((again.added, again.updated, again.removed), (0, 0, 0));

    fs::remove_file(music.join("a/2.wav")).unwrap();
    song(
        &music.join("a/1.wav"),
        "改名了",
        "乙",
        "合輯",
        1,
        &[(ItemKey::Genre, "Rock and a longer tag")],
    );
    let changed = library.scan(|_| {}).unwrap();
    assert_eq!((changed.updated, changed.removed), (1, 1));
    assert_eq!(
        library.playback(first).unwrap().0,
        music.join("a/1.wav"),
        "更新後 ID 不變"
    );
}

#[test]
fn unplugged_drive_keeps_its_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("usb");
    song(&music.join("1.wav"), "歌", "甲", "乙", 1, &[]);
    let library = Library::open(&dir.path().join("library.db")).unwrap();
    library.add_folder(&music.to_string_lossy()).unwrap();
    library.scan(|_| {}).unwrap();
    fs::rename(&music, dir.path().join("gone")).unwrap();
    let report = library.scan(|_| {}).unwrap();
    assert_eq!((report.unavailable.len(), report.removed), (1, 0));
    assert_eq!(library.tracks("", 10, 0).unwrap().total, 1);
}
