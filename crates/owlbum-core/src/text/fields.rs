//! Messages for photo info fields (issue 311).

/// `invalid_field`: the list or a value names a field the album lacks, or
/// changes what cannot be changed.
pub const UNKNOWN: &str = "That field is no longer in this album.";

/// `invalid_field`: a field with no name.
pub const NO_NAME: &str = "Give the field a name.";

/// `invalid_field`: a name with a colon or a double quote.
pub const NAME_CHARACTERS: &str = "A field's name cannot have a colon or a double quote.";

/// `invalid_field`: a list field with no choices.
pub const NO_CHOICES: &str = "Add at least one choice.";

/// `invalid_field`: a name longer than `max` characters.
pub fn name_too_long(max: usize) -> String {
    format!("Use at most {max} characters for a field's name.")
}

/// `invalid_field`: a name the program uses.
pub fn name_taken(name: &str) -> String {
    format!("\u{201c}{name}\u{201d} is a word Owlbum uses. Choose another name.")
}

/// `invalid_field`: two fields with one name.
pub fn name_twice(name: &str) -> String {
    format!("Two fields are named \u{201c}{name}\u{201d}. Give each its own name.")
}

/// `invalid_field`: more than `max` fields.
pub fn too_many(max: usize) -> String {
    format!("An album can have at most {max} fields of your own.")
}

/// `invalid_field`: more than `max` choices.
pub fn too_many_choices(max: usize) -> String {
    format!("A list can have at most {max} choices.")
}

/// `invalid_field`: a choice longer than `max` characters.
pub fn choice_too_long(max: usize) -> String {
    format!("Use at most {max} characters for a choice.")
}

/// `invalid_field`: a one-line value longer than `max` characters.
pub fn value_too_long(max: usize) -> String {
    format!("Use at most {max} characters.")
}

/// `invalid_field`: a value that is not one of the field's choices.
pub fn not_a_choice(value: &str) -> String {
    format!("\u{201c}{value}\u{201d} is not one of this field's choices.")
}
