use super::*;

fn at(
    lat: f64,
    lon: f64,
) -> (
    Option<&'static str>,
    Option<&'static str>,
    Option<&'static str>,
) {
    let l = locality_at(lat, lon);
    (l.city, l.region, l.country)
}

#[test]
fn the_bundled_places_load() {
    let p = places();
    assert_eq!(p.countries.len(), 258);
    assert!(p.regions.len() > 3000, "{}", p.regions.len());
    assert!(p.cities.len() > 25_000, "{}", p.cities.len());
    // Every country name is one country_at can answer.
    let names: std::collections::HashSet<&str> = country::outlines()
        .countries
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert!(p.countries.keys().all(|n| names.contains(n.as_str())));
}

#[test]
fn cities_with_their_region_and_country() {
    let cases = [
        (
            (49.2827, -123.1207),
            "Vancouver",
            "British Columbia",
            "Canada",
        ),
        // The Eiffel Tower: Paris, not one of its arrondissements.
        ((48.8584, 2.2945), "Paris", "Île-de-France", "France"),
        ((51.5007, -0.1246), "London", "England", "United Kingdom"),
        (
            (-33.8688, 151.2093),
            "Sydney",
            "New South Wales",
            "Australia",
        ),
        ((35.01, 135.77), "Kyoto", "Kyōto Prefecture", "Japan"),
        ((49.25, -122.98), "Burnaby", "British Columbia", "Canada"),
    ];
    for ((lat, lon), city, region, country) in cases {
        assert_eq!(
            at(lat, lon),
            (Some(city), Some(region), Some(country)),
            "{lat}, {lon}"
        );
    }
}

#[test]
fn a_city_stays_on_its_side_of_a_border() {
    // Strasbourg and Kehl, across the Rhine.
    assert_eq!(
        at(48.5734, 7.7521),
        (Some("Strasbourg"), Some("Grand Est"), Some("France"))
    );
    assert_eq!(
        at(48.5600, 7.8300),
        (Some("Kehl"), Some("Baden-Württemberg"), Some("Germany"))
    );
    // Ottawa and Gatineau, across a provincial border.
    assert_eq!(
        at(45.4215, -75.6972),
        (Some("Ottawa"), Some("Ontario"), Some("Canada"))
    );
    assert_eq!(
        at(45.4765, -75.7013),
        (Some("Gatineau"), Some("Quebec"), Some("Canada"))
    );
}

#[test]
fn a_rural_place_has_a_region_but_no_city() {
    // The Chilcotin plateau and Whistler, both farther than 25 km from a
    // city of 15,000 people.
    assert_eq!(
        at(52.0, -124.5),
        (None, Some("British Columbia"), Some("Canada"))
    );
    assert_eq!(
        at(50.116, -122.95),
        (None, Some("British Columbia"), Some("Canada"))
    );
}

#[test]
fn the_sea_and_bad_input_have_nothing() {
    assert_eq!(locality_at(0.0, -30.0), Locality::default());
    assert_eq!(locality_at(91.0, 0.0), Locality::default());
    assert_eq!(locality_at(f64::NAN, 0.0), Locality::default());
    // Just off the coast, the coast's region and nearest city.
    assert_eq!(
        at(49.30, -123.25),
        (
            Some("West Vancouver"),
            Some("British Columbia"),
            Some("Canada")
        )
    );
}

#[test]
fn near_the_antimeridian_and_the_poles() {
    // Fiji's Taveuni straddles 180 degrees; the lookup must not panic or
    // wrap wrongly on either side.
    let (_, _, country) = at(-16.8, 179.99);
    assert_eq!(country, Some("Fiji"));
    let (_, _, country) = at(-16.8, -179.99);
    assert_eq!(country, Some("Fiji"));
    assert_eq!(at(89.99, 10.0).0, None);
}
