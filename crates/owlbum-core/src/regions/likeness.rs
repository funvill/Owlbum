//! Who a face might be (docs/07-tagging.md, "Faces"; issue 356): what a
//! model made of each face, and how alike it is to the faces people named.

use std::collections::{BTreeMap, HashMap};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{Found, Kind, Rect, failed};
use crate::album::schema;
use crate::error::AppResult;

/// Two faces whose vectors are at this cosine are as likely one person as
/// two. OpenCV's limit for SFace is 0.363 for a pair; the mean of a
/// person's best faces lies higher, also for a stranger (issue 356: on an
/// album of 541 photos the two kinds parted between 0.35 and 0.45).
const EVEN: f32 = 0.40;
/// How fast the percentage moves away from there.
const STEEP: f32 = 14.0;
/// A person is as like a face as the mean of this many of their best faces.
const BEST: usize = 3;
/// At most this many of a person's faces are compared, the newest ones.
const MOST: usize = 60;
/// A person below this is no suggestion, only a place in the picker's list.
pub const LIKELY: u8 = 50;

/// Faces nobody knows are one person from this cosine to their mean.
const ALIKE: f32 = 0.5;

/// A person's faces: each one's region and numbers.
type Faces = Vec<(i64, Vec<f32>)>;

/// How sure Owlbum is, in per cent. Never 0 or 100: it is a guess.
pub fn percent(cosine: f32) -> u8 {
    let p = 100.0 / (1.0 + (-STEEP * (cosine - EVEN)).exp());
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let p = p.round().clamp(1.0, 99.0) as u8;
    p
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn vector(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect()
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() {
        return -1.0;
    }
    // Eight sums side by side, which the processor does at once: the Faces
    // page compares every face with every named one.
    let (a, rest_a) = a.as_chunks::<8>();
    let (b, rest_b) = b.as_chunks::<8>();
    let mut sums = [0.0f32; 8];
    for (x, y) in a.iter().zip(b) {
        for i in 0..8 {
            sums[i] += x[i] * y[i];
        }
    }
    let rest: f32 = rest_a.iter().zip(rest_b).map(|(x, y)| x * y).sum();
    sums.iter().sum::<f32>() + rest
}

/// Stores what `model` made of the face of `region`; None changes nothing.
pub(super) fn keep(
    tx: &Transaction<'_>,
    region: i64,
    model: &str,
    likeness: Option<&[f32]>,
) -> AppResult<()> {
    if let Some(v) = likeness {
        tx.prepare_cached(
            "INSERT OR REPLACE INTO face_vectors (region_id, model_id, vector) VALUES (?1, ?2, ?3)",
        )
        .map_err(failed)?
        .execute(params![region, model, blob(v)])
        .map_err(failed)?;
    }
    Ok(())
}

/// Adds the vectors to faces read back from `photo`, to copy them.
pub fn fill(conn: &Connection, photo: i64, model: &str, found: &mut [Found]) -> AppResult<()> {
    let mut st = conn
        .prepare_cached(
            "SELECT v.vector FROM regions r JOIN face_vectors v ON v.region_id = r.id
              WHERE r.photo_id = ?1 AND v.model_id = ?2 AND r.x = ?3 AND r.y = ?4
                AND r.w = ?5 AND r.h = ?6",
        )
        .map_err(failed)?;
    for f in found.iter_mut().filter(|f| f.kind == Kind::Face) {
        f.likeness = st
            .query_row(params![photo, model, f.at.x, f.at.y, f.at.w, f.at.h], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .optional()
            .map_err(failed)?
            .map(|b| vector(&b));
    }
    Ok(())
}

/// The faces of one model that people gave a name, by person.
pub struct Known {
    /// Each face with the row of its box.
    people: Vec<(String, Faces)>,
}

impl Known {
    /// Every named face of the album: named by a person, or found where the
    /// file names one. A name counts while it is among the photo's People.
    pub fn read(conn: &Connection, model: &str) -> AppResult<Self> {
        let mut people: BTreeMap<String, Vec<(i64, Vec<f32>)>> = BTreeMap::new();
        if schema::version(conn)? < 10 {
            return Ok(Self { people: Vec::new() });
        }
        let mut st = conn
            .prepare_cached(
                "SELECT p.name, v.region_id, v.vector
                   FROM face_vectors v
                   JOIN regions r ON r.id = v.region_id
                   JOIN regions n ON n.photo_id = r.photo_id AND n.kind = 'face'
                    AND (n.id = r.id AND n.origin = 'person' AND n.state = 'confirmed'
                         OR n.origin = 'file' AND r.state = 'found'
                        AND n.x + n.w / 2 BETWEEN r.x AND r.x + r.w
                        AND n.y + n.h / 2 BETWEEN r.y AND r.y + r.h
                        AND r.x + r.w / 2 BETWEEN n.x AND n.x + n.w
                        AND r.y + r.h / 2 BETWEEN n.y AND n.y + n.h)
                   JOIN people p ON p.name = n.label
                   JOIN photo_people pp ON pp.person_id = p.id AND pp.photo_id = r.photo_id
                  WHERE v.model_id = ?1
                  ORDER BY v.region_id DESC",
            )
            .map_err(failed)?;
        let rows = st
            .query_map([model], |r| {
                Ok((r.get::<_, String>(0)?, r.get(1)?, r.get::<_, Vec<u8>>(2)?))
            })
            .map_err(failed)?;
        for row in rows {
            let (name, id, bytes) = row.map_err(failed)?;
            let faces = people.entry(name).or_default();
            if faces.len() < MOST {
                faces.push((id, vector(&bytes)));
            }
        }
        Ok(Self {
            people: people.into_iter().collect(),
        })
    }

    /// Everyone, the likeliest first, with how sure Owlbum is. A face that
    /// is `known` already is not compared with itself.
    pub fn rank(&self, face: &[f32], known: Option<i64>) -> Vec<(&str, u8)> {
        let mut out: Vec<(&str, f32)> = self
            .people
            .iter()
            .filter_map(|(name, faces)| {
                let mut all: Vec<f32> = faces
                    .iter()
                    .filter(|(id, _)| Some(*id) != known)
                    .map(|(_, f)| cosine(face, f))
                    .collect();
                if all.is_empty() {
                    return None;
                }
                all.sort_by(|a, b| b.total_cmp(a));
                all.truncate(BEST);
                #[allow(clippy::cast_precision_loss)]
                let mean = all.iter().sum::<f32>() / all.len() as f32;
                Some((name.as_str(), mean))
            })
            .collect();
        out.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.into_iter().map(|(n, c)| (n, percent(c))).collect()
    }
}

/// What a model made of one face. None for a box that has nothing.
pub(super) fn of(
    conn: &Connection,
    photo: i64,
    region: i64,
) -> AppResult<Option<(String, Vec<f32>)>> {
    conn.prepare_cached(
        "SELECT v.model_id, v.vector FROM face_vectors v JOIN regions r ON r.id = v.region_id
          WHERE v.region_id = ?1 AND r.photo_id = ?2",
    )
    .map_err(failed)?
    .query_row([region, photo], |r| {
        Ok((r.get(0)?, r.get::<_, Vec<u8>>(1)?))
    })
    .optional()
    .map_err(failed)
    .map(|v| v.map(|(model, b)| (model, vector(&b))))
}

/// What a model made of every face, by region.
pub(super) fn all(conn: &Connection) -> AppResult<HashMap<i64, (String, Vec<f32>)>> {
    conn.prepare_cached("SELECT region_id, model_id, vector FROM face_vectors")
        .map_err(failed)?
        .query_map([], |r| {
            Ok((r.get(0)?, (r.get(1)?, vector(&r.get::<_, Vec<u8>>(2)?))))
        })
        .map_err(failed)?
        .collect::<Result<_, _>>()
        .map_err(failed)
}

/// `name` is not suggested for the face of `region` again.
pub(super) fn refuse(tx: &Transaction<'_>, region: i64, name: &str) -> AppResult<()> {
    tx.prepare_cached("INSERT OR IGNORE INTO face_refusals (region_id, name) VALUES (?1, ?2)")
        .map_err(failed)?
        .execute(params![region, name])
        .map_err(failed)?;
    Ok(())
}

/// Who the faces found in a photo are not, by place.
pub(super) fn refused(conn: &Connection, photo: i64) -> AppResult<Vec<(Rect, String)>> {
    conn.prepare_cached(
        "SELECT r.x, r.y, r.w, r.h, f.name FROM face_refusals f
           JOIN regions r ON r.id = f.region_id WHERE r.photo_id = ?1",
    )
    .map_err(failed)?
    .query_map([photo], |r| {
        let at = Rect {
            x: r.get(0)?,
            y: r.get(1)?,
            w: r.get(2)?,
            h: r.get(3)?,
        };
        Ok((at, r.get(4)?))
    })
    .map_err(failed)?
    .collect::<Result<_, _>>()
    .map_err(failed)
}

/// Sorts faces into look-alikes, each with the first group whose mean is
/// like it. None for a face like no other; the numbers go from 0, the
/// largest group first.
pub(super) fn groups(faces: &[(&str, &[f32])]) -> Vec<Option<u32>> {
    struct Group<'a> {
        model: &'a str,
        sum: Vec<f32>,
        /// The length of `sum`.
        length: f32,
        members: Vec<usize>,
    }
    let mut all: Vec<Group<'_>> = Vec::new();
    for (i, (model, face)) in faces.iter().enumerate() {
        let nearest = all
            .iter_mut()
            .filter(|g| g.model == *model && g.sum.len() == face.len())
            .map(|g| (cosine(&g.sum, face) / g.length, g))
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(like, _)| *like > ALIKE);
        match nearest {
            Some((_, g)) => {
                for (s, v) in g.sum.iter_mut().zip(*face) {
                    *s += v;
                }
                g.length = cosine(&g.sum, &g.sum).sqrt();
                g.members.push(i);
            }
            None => all.push(Group {
                model,
                sum: face.to_vec(),
                length: cosine(face, face).sqrt(),
                members: vec![i],
            }),
        }
    }
    all.retain(|g| g.members.len() > 1);
    all.sort_by_key(|g| std::cmp::Reverse(g.members.len()));
    let mut out = vec![None; faces.len()];
    for (n, g) in (0..).zip(&all) {
        for i in &g.members {
            out[*i] = Some(n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percentage_is_never_certain_and_is_even_at_the_limit() {
        assert_eq!(percent(EVEN), LIKELY);
        assert_eq!(percent(-1.0), 1);
        assert_eq!(percent(1.0), 99);
        // What a stranger scored on a real album, and what the person did.
        assert!(percent(0.28) < 20 && percent(0.69) > 95);
    }

    #[test]
    fn look_alikes_share_a_group_and_a_lone_face_has_none() {
        let (a, b, c) = ([1.0, 0.0], [0.0, 1.0], [0.96, 0.28]);
        let faces: Vec<(&str, &[f32])> =
            vec![("m", &b), ("m", &a), ("m", &c), ("m", &a), ("other", &b)];
        assert_eq!(groups(&faces), [None, Some(0), Some(0), Some(0), None]);
    }
}
