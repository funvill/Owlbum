//! Every face of the album on one page, with who each might be, and the
//! names the face picker offers (docs/07-tagging.md, "Faces"; issue 356).

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, params};
use serde::Serialize;
use ts_rs::TS;

use super::likeness::{self, Known, LIKELY};
use super::{faces, failed};
use crate::album::{Album, schema};
use crate::error::{AppError, AppResult, ErrorCode};
use crate::info::typed;
use crate::tagging::{store::relabel, tagger::FACES_ID, tags::ObjectRegion};

/// One name the face picker offers.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct FacePerson {
    pub name: String,
    /// The photos the name is on.
    pub count: u32,
    /// How sure Owlbum is that this is the person, 1 to 99. None when there
    /// is nothing to compare, or a person said it is not.
    pub percent: Option<u8>,
}

/// Who a face might be.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct FaceGuess {
    pub name: String,
    pub percent: u8,
}

/// One face of the album.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AlbumFace {
    #[ts(type = "number")]
    pub photo: i64,
    pub thumb_key: String,
    pub width: u32,
    pub height: u32,
    /// Its label is the person's name, or empty.
    pub region: ObjectRegion,
    pub guess: Option<FaceGuess>,
    /// Faces nobody was found for that look alike share a number.
    pub group: Option<u32>,
}

/// A photo a person is on with no face of theirs marked: their name was
/// typed under People, or came from the file (issue 358).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct PersonPhoto {
    pub name: String,
    #[ts(type = "number")]
    pub photo: i64,
    pub thumb_key: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AlbumFaces {
    /// The newest photos first.
    pub faces: Vec<AlbumFace>,
    /// The other photos of the people who have a face here, the newest first.
    pub faceless: Vec<PersonPhoto>,
    /// How many found faces have nothing to compare yet: they were found by
    /// an earlier version.
    pub waiting: u32,
}

/// What a model made of each face of the album, by region.
type Vectors = HashMap<i64, (String, Vec<f32>)>;

/// At most this many unknown faces are sorted into look-alikes: the time
/// grows with the square of their number.
const GROUPED: usize = 5000;

fn refusals(conn: &Connection) -> AppResult<HashMap<i64, Vec<String>>> {
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    let mut st = conn
        .prepare_cached("SELECT region_id, name FROM face_refusals")
        .map_err(failed)?;
    let rows = st
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(failed)?;
    for row in rows {
        let (id, name) = row.map_err(failed)?;
        out.entry(id).or_default().push(name);
    }
    Ok(out)
}

/// Everyone in the album, the person a face looks most like first. Those it
/// cannot be compared with follow, the most used first.
pub fn people(album: &Album, photo: i64, region: i64) -> AppResult<Vec<FacePerson>> {
    let mut out: Vec<FacePerson> = typed::album_people(album)?
        .into_iter()
        .map(|p| FacePerson {
            name: p.name,
            count: p.count,
            percent: None,
        })
        .collect();
    album.db().read(|conn| {
        if schema::version(conn)? < 10 {
            return Ok(());
        }
        let Some((model, face)) = likeness::of(conn, photo, region)? else {
            return Ok(());
        };
        let refused = refusals(conn)?.remove(&region).unwrap_or_default();
        let known = Known::read(conn, &model)?;
        for (name, percent) in known.rank(&face, Some(region)) {
            if let Some(p) = out.iter_mut().find(|p| p.name == name)
                && !refused.iter().any(|r| r == name)
            {
                p.percent = Some(percent);
            }
        }
        Ok(())
    })?;
    // Stable: the ones with no percentage keep their order.
    out.sort_by_key(|p| std::cmp::Reverse(p.percent));
    Ok(out)
}

/// The photos with a face that are in the album and not hidden, the newest
/// first: id, thumbnail and size.
fn photos(conn: &Connection) -> AppResult<Vec<(i64, String, u32, u32)>> {
    conn.prepare_cached(
        "SELECT id, thumb_key, width, height FROM photos
          WHERE missing = 0 AND hidden = 0 AND id IN
                (SELECT photo_id FROM regions WHERE kind = 'face' AND state != 'removed')
          ORDER BY coalesce(date_override, captured_at) DESC, id DESC",
    )
    .map_err(failed)?
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
    .map_err(failed)?
    .collect::<Result<_, _>>()
    .map_err(failed)
}

/// The faces a tagger found in a photo that nobody named.
fn found(conn: &Connection, photo: i64) -> AppResult<Vec<ObjectRegion>> {
    conn.prepare_cached(
        "SELECT id, score, x, y, w, h, tagger FROM regions
          WHERE photo_id = ?1 AND kind = 'face' AND origin = 'model' AND state = 'found'
          ORDER BY id",
    )
    .map_err(failed)?
    .query_map([photo], |r| {
        Ok(ObjectRegion {
            id: r.get(0)?,
            label: String::new(),
            score: r.get(1)?,
            x: r.get(2)?,
            y: r.get(3)?,
            w: r.get(4)?,
            h: r.get(5)?,
            checked: false,
            part: false,
            source: r.get(6)?,
        })
    })
    .map_err(failed)?
    .collect::<Result<_, _>>()
    .map_err(failed)
}

/// Every face of the album. Unknown faces at least `alike` per cent like
/// each other are grouped (the Faces page's slider, issue 361); a value
/// outside the slider's range is taken to its nearest end.
pub fn album_faces(album: &Album, alike: u8) -> AppResult<AlbumFaces> {
    let alike = alike.clamp(likeness::ALIKE_LEAST, likeness::ALIKE_MOST);
    album.db().read(|conn| read(conn, alike))
}

fn read(conn: &Connection, alike_at: u8) -> AppResult<AlbumFaces> {
    let mut out = AlbumFaces {
        faces: Vec::new(),
        faceless: Vec::new(),
        waiting: 0,
    };
    if schema::version(conn)? < 10 {
        return Ok(out);
    }
    let vectors: Vectors = likeness::all(conn)?;
    let refused = refusals(conn)?;
    let mut known: HashMap<&str, Known> = HashMap::new();
    for (model, _) in vectors.values() {
        if !known.contains_key(model.as_str()) {
            known.insert(model, Known::read(conn, model)?);
        }
    }
    let mut unknown: Vec<usize> = Vec::new();
    for (photo, thumb_key, width, height) in photos(conn)? {
        let here = faces::visible(conn, photo, found(conn, photo)?)?.unwrap_or_default();
        let named: Vec<String> = here
            .iter()
            .filter(|f| !f.label.is_empty())
            .map(|f| f.label.clone())
            .collect();
        for region in here {
            let mut guess = None;
            if region.label.is_empty() {
                match vectors.get(&region.id) {
                    Some((model, face)) => {
                        let no = refused.get(&region.id);
                        // Nobody is in a photo twice.
                        guess = known[model.as_str()]
                            .rank(face, None)
                            .into_iter()
                            .find(|(n, _)| {
                                !named.iter().any(|x| x == n)
                                    && !no.is_some_and(|no| no.iter().any(|x| x == n))
                            })
                            .filter(|(_, percent)| *percent >= LIKELY)
                            .map(|(name, percent)| FaceGuess {
                                name: name.to_owned(),
                                percent,
                            });
                        if guess.is_none() {
                            unknown.push(out.faces.len());
                        }
                    }
                    None => out.waiting += 1,
                }
            }
            out.faces.push(AlbumFace {
                photo,
                thumb_key: thumb_key.clone(),
                width,
                height,
                region,
                guess,
                group: None,
            });
        }
    }
    let alike: Vec<(&str, &[f32])> = unknown
        .iter()
        .take(GROUPED)
        .map(|i| {
            let (model, face) = &vectors[&out.faces[*i].region.id];
            (model.as_str(), face.as_slice())
        })
        .collect();
    let groups = likeness::groups(&alike, alike_at);
    for (i, group) in unknown.into_iter().zip(groups) {
        out.faces[i].group = group;
    }
    out.faceless = faceless(conn, &out.faces)?;
    Ok(out)
}

/// The photos of the people in `faces` that have no face with their name.
fn faceless(conn: &Connection, faces: &[AlbumFace]) -> AppResult<Vec<PersonPhoto>> {
    let key = |name: &str| name.to_lowercase();
    let people: HashSet<String> = faces.iter().map(|f| key(&f.region.label)).collect();
    let marked: HashSet<(i64, String)> = faces
        .iter()
        .map(|f| (f.photo, key(&f.region.label)))
        .collect();
    let mut st = conn
        .prepare_cached(
            "SELECT n.name, p.id, p.thumb_key, p.width, p.height FROM photo_people pp
               JOIN people n ON n.id = pp.person_id
               JOIN photos p ON p.id = pp.photo_id
              WHERE p.missing = 0 AND p.hidden = 0
              ORDER BY coalesce(p.date_override, p.captured_at) DESC, p.id DESC",
        )
        .map_err(failed)?;
    let rows = st
        .query_map([], |r| {
            Ok(PersonPhoto {
                name: r.get(0)?,
                photo: r.get(1)?,
                thumb_key: r.get(2)?,
                width: r.get(3)?,
                height: r.get(4)?,
            })
        })
        .map_err(failed)?;
    let mut out = Vec::new();
    for row in rows {
        let row = row.map_err(failed)?;
        let name = key(&row.name);
        if people.contains(&name) && !marked.contains(&(row.photo, name)) {
            out.push(row);
        }
    }
    Ok(out)
}

/// Deletes everything Owlbum made of faces: the boxes it found, the names
/// tied to them and what it compares. The photos keep their People, and the
/// faces a file names stay, since the file has them. Not an Undo step.
pub fn delete(album: &Album) -> AppResult<u64> {
    if let Some(message) = album.db().view_only_message() {
        return Err(AppError::new(ErrorCode::ViewOnly, message));
    }
    album.write_photos(|tx, touched| {
        // Overwritten in the file, not only marked as free.
        tx.pragma_update(None, "secure_delete", true)
            .map_err(failed)?;
        let ids: Vec<i64> = tx
            .prepare(
                "SELECT DISTINCT photo_id FROM tags WHERE tagger = ?1 OR tagger IN
                        (SELECT tagger FROM regions WHERE kind = 'face' AND tagger IS NOT NULL)
                 UNION SELECT photo_id FROM regions WHERE kind = 'face' AND origin != 'file'",
            )
            .map_err(failed)?
            .query_map([FACES_ID], |r| r.get(0))
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)?;
        tx.execute(
            "DELETE FROM tags WHERE tagger = ?1 OR tagger IN
                (SELECT tagger FROM regions WHERE kind = 'face' AND tagger IS NOT NULL)",
            params![FACES_ID],
        )
        .map_err(failed)?;
        tx.execute_batch(
            "DELETE FROM face_vectors; DELETE FROM face_refusals;
             DELETE FROM regions WHERE kind = 'face' AND origin != 'file';",
        )
        .map_err(failed)?;
        for id in ids {
            relabel(tx, id)?;
            touched.photo(id);
        }
        Ok(())
    })?;
    Ok(album.next_revision())
}
