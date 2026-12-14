// This area's code goes here. See the area list in lib.rs.

/// Country outlines, the Country row and the country search (#25).
pub mod country;
/// One photo's details for the details panel (`photo_detail`, #23).
pub mod detail;
/// EXIF values typed in the album (`photo_set_exif`, issue 280).
pub mod exif_edit;
/// Every EXIF tag of a photo's file (`photo_exif`, owner's feedback #167).
pub mod exif_list;
/// Photo info fields (`album_fields`, `album_fields_set`, issue 311).
pub mod fields;
/// One photo's histogram (`photo_histogram`, #23).
pub mod histogram;
/// States, provinces and cities, the rest of the Location row (#267).
pub mod locality;
/// A person's name changed everywhere (`album_person_rename`, issue 359).
pub mod rename;
/// Typed info and the album's people (`photo_set_info`, `album_people`, #24).
pub mod travel;
pub mod typed;
