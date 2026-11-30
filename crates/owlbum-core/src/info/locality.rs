//! States, provinces and cities: the rest of the details panel's Location
//! row ("Vancouver, British Columbia, Canada"), from Natural Earth's admin-1
//! outlines and GeoNames' cities of 15,000 people or more, bundled in
//! `data/places.bin` (docs/04-browsing.md, "Place rows";
//! docs/01-architecture.md, "Dependencies chosen"). Nothing is fetched.
//!
//! The data file is written by `scripts/places.mjs`, which describes its
//! format and which names it keeps. It is read once, on first use.
//!
//! Rules:
//! - The country is [`country_at`]'s; with no country (open sea, bad input)
//!   there is no region or city either.
//! - The region is the one of that country whose outline holds the place,
//!   else the one of that country with the nearest outline within
//!   [`SEA_MARGIN_KM`] (the sea near a coast, and the margin the simplified
//!   borders need). An admin-1 area Natural Earth gives no name has none.
//! - The city is the nearest one within [`CITY_KM`] that is in the same
//!   country and, when both are known, the same region, so a place in
//!   Ottawa is never named after Gatineau across the river.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::country::{self, Reader, SEA_MARGIN_KM, Shapes, UNIT, country_at};

/// How far the nearest city may be for a place to take its name. Farther
/// out, the Location row gives only the region and country.
pub const CITY_KM: f64 = 25.0;

/// The bundled data (`scripts/places.mjs` writes it).
static DATA: &[u8] = include_bytes!("../../data/places.bin");

/// "Not known" in a city's country or region.
const NONE: u16 = u16::MAX;
const EARTH_RADIUS_KM: f64 = 6371.0;

/// Where a place is, each part `None` when not known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Locality {
    pub city: Option<&'static str>,
    pub region: Option<&'static str>,
    pub country: Option<&'static str>,
}

struct City {
    name: String,
    lat: f64,
    lon: f64,
    country: u16,
    region: u16,
}

struct Region {
    name: String,
    country: u16,
}

pub(crate) struct Places {
    /// The file's country index of each country name.
    countries: HashMap<String, u16>,
    regions: Vec<Region>,
    shapes: Shapes,
    cities: Vec<City>,
    /// The cities in each one-degree cell, by whole degrees of latitude and
    /// longitude.
    grid: HashMap<(i16, i16), Vec<u32>>,
}

/// The places, read on first use.
fn places() -> &'static Places {
    static PLACES: OnceLock<Places> = OnceLock::new();
    PLACES.get_or_init(|| parse(DATA).expect("the bundled places are well formed"))
}

/// Reads the data file. `None` when it is malformed.
fn parse(data: &[u8]) -> Option<Places> {
    let mut r = Reader::new(data);
    if r.take(8)? != b"OWLPLAC1" {
        return None;
    }
    let mut countries = HashMap::new();
    for i in 0..r.u16()? {
        countries.insert(r.name()?, i);
    }
    let count = usize::from(r.u16()?);
    let mut regions = Vec::with_capacity(count);
    let mut rings = Vec::with_capacity(count);
    for _ in 0..count {
        let name = r.name()?;
        let country = r.u16()?;
        rings.push(r.rings()?);
        regions.push(Region { name, country });
    }
    let count = r.u32()? as usize;
    let mut cities = Vec::with_capacity(count.min(1 << 20));
    let mut grid: HashMap<(i16, i16), Vec<u32>> = HashMap::new();
    let (mut x, mut y) = (0i32, 0i32);
    for i in 0..count {
        let name = r.name()?;
        let (country, region) = (r.u16()?, r.u16()?);
        x = x.checked_add(r.delta()?)?;
        y = y.checked_add(r.delta()?)?;
        let (lat, lon) = (f64::from(y) / UNIT, f64::from(x) / UNIT);
        grid.entry(cell(lat, lon))
            .or_default()
            .push(u32::try_from(i).ok()?);
        cities.push(City {
            name,
            lat,
            lon,
            country,
            region,
        });
    }
    if !r.done() {
        return None;
    }
    Some(Places {
        countries,
        regions,
        shapes: Shapes::new(&rings)?,
        cities,
        grid,
    })
}

/// The one-degree cell that holds a point.
fn cell(lat: f64, lon: f64) -> (i16, i16) {
    // Both are in range, so the floors fit.
    #[allow(clippy::cast_possible_truncation)]
    (lat.floor() as i16, lon.floor() as i16)
}

/// The great-circle distance in kilometres.
fn distance_km(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_KM * a.sqrt().min(1.0).asin()
}

/// The city, region and country of a place; all `None` in open sea and for
/// a latitude or longitude that is out of range or not a number.
pub fn locality_at(lat: f64, lon: f64) -> Locality {
    let Some(country) = country_at(lat, lon) else {
        return Locality::default();
    };
    let p = places();
    let Some(&c) = p.countries.get(country) else {
        return Locality {
            country: Some(country),
            ..Locality::default()
        };
    };
    let region = p.region(lat, lon, c);
    Locality {
        city: p.city(lat, lon, c, region),
        region: region
            .map(|r| p.regions[usize::from(r)].name.as_str())
            .filter(|n| !n.is_empty()),
        country: Some(country),
    }
}

impl Places {
    /// The region of country `c` that holds the place, else the nearest
    /// within the sea margin.
    fn region(&self, lat: f64, lon: f64, c: u16) -> Option<u16> {
        let ours = |r: u16| self.regions[usize::from(r)].country == c;
        let (x, y) = (lon * UNIT, lat * UNIT);
        self.shapes
            .containing(x, y, ours)
            .or_else(|| self.shapes.nearest(x, y, SEA_MARGIN_KM, ours))
    }

    /// The nearest city within [`CITY_KM`] in country `c` and, when both
    /// are known, region `region`.
    fn city(&self, lat: f64, lon: f64, c: u16, region: Option<u16>) -> Option<&str> {
        let reach_lat = (CITY_KM / country::KM_PER_DEGREE).ceil();
        let km_per_lon = country::KM_PER_DEGREE * lat.to_radians().cos();
        let reach_lon = if km_per_lon * 180.0 > CITY_KM {
            (CITY_KM / km_per_lon).ceil().min(180.0)
        } else {
            180.0
        };
        let (cy, cx) = cell(lat, lon);
        // Both reaches are small whole numbers.
        #[allow(clippy::cast_possible_truncation)]
        let (ry, rx) = (reach_lat as i16, reach_lon as i16);
        let mut best: Option<(f64, &City)> = None;
        for dy in -ry..=ry {
            for dx in -rx..=rx {
                let x = (cx + dx + 180).rem_euclid(360) - 180;
                let Some(ids) = self.grid.get(&(cy + dy, x)) else {
                    continue;
                };
                for &i in ids {
                    let city = &self.cities[i as usize];
                    if (city.country != NONE && city.country != c)
                        || region.is_some_and(|r| city.region != NONE && city.region != r)
                    {
                        continue;
                    }
                    let d = distance_km(lat, lon, city.lat, city.lon);
                    if d <= CITY_KM && best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, city));
                    }
                }
            }
        }
        best.map(|(_, city)| city.name.as_str())
    }
}

#[cfg(test)]
mod tests;
