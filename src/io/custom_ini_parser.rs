use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Index;
use indexmap::IndexMap;

/// The lookup form of a section header or key: names that differ only in
/// case, or in surrounding spaces, are the same name.
pub fn fold(name: &str) -> Cow<'_, str> {
    let name = name.trim();
    if name.bytes().any(|b| b.is_ascii_uppercase()) {
        Cow::Owned(name.to_ascii_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// `name` without `prefix`, matched ignoring case; the rest keeps its spelling.
pub fn strip_prefix_ignore_case<'a>(name: &'a str, prefix: &str) -> Option<&'a str> {
    let head = name.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) { Some(&name[prefix.len()..]) } else { None }
}

/// A value stored in a [`FoldMap`], which knows its own name as written.
pub trait Named {
    fn written_name(&self) -> &str;
}

/// An insertion-ordered map whose lookups ignore case. Each value carries its
/// name as written; the folded key is kept private so that no caller can take
/// a name from it by mistake.
#[derive(Debug, Clone)]
pub struct FoldMap<V> {
    inner: IndexMap<String, V>,
}

impl<V: Named> FoldMap<V> {
    pub fn new() -> Self {
        FoldMap { inner: IndexMap::new() }
    }

    pub fn get(&self, name: &str) -> Option<&V> {
        self.inner.get(fold(name).as_ref())
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut V> {
        self.inner.get_mut(fold(name).as_ref())
    }

    pub fn contains_key(&self, name: &str) -> bool {
        self.inner.contains_key(fold(name).as_ref())
    }

    /// Inserts `value` under its own name. A value already under that name
    /// (in any case) is replaced in place and returned.
    pub fn insert(&mut self, value: V) -> Option<V> {
        let key = fold(value.written_name()).into_owned();
        self.inner.insert(key, value)
    }

    pub fn shift_remove(&mut self, name: &str) -> Option<V> {
        self.inner.shift_remove(fold(name).as_ref())
    }

    pub fn retain(&mut self, mut keep: impl FnMut(&V) -> bool) {
        self.inner.retain(|_, v| keep(v));
    }

    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.inner.values()
    }

    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.inner.values_mut()
    }

    /// Each value with its folded name, for matching against Kalix's own
    /// (lowercase) vocabulary. Names shown or written come from the value.
    pub fn iter_folded(&self) -> impl Iterator<Item = (&str, &V)> {
        self.inner.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl<V: Named> Default for FoldMap<V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<V: Named> Index<&str> for FoldMap<V> {
    type Output = V;
    fn index(&self, name: &str) -> &V {
        self.get(name).unwrap_or_else(|| panic!("no entry '{}'", name))
    }
}

impl<'a, V> IntoIterator for &'a FoldMap<V> {
    type Item = &'a V;
    type IntoIter = indexmap::map::Values<'a, String, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.inner.values()
    }
}

impl<V> IntoIterator for FoldMap<V> {
    type Item = V;
    type IntoIter = indexmap::map::IntoValues<String, V>;
    fn into_iter(self) -> Self::IntoIter {
        self.inner.into_values()
    }
}

#[derive(Debug, Clone)]
pub struct IniProperty {
    /// The key (or bare list entry) as written
    pub key: String,
    /// Clean, joined value
    pub value: String,
    /// Line where property starts
    pub line_number: usize,
    /// Original lines for round-tripping
    pub raw_lines: Vec<String>,
    /// Comments and blank lines before this property
    pub leading_lines: Vec<String>,
    /// Inline comments indexed by continuation line (0=first line, 1=second line, etc.)
    pub comments: Vec<Option<String>>,
    /// Used for mark-and-sweep updates
    pub valid: bool,
}

#[derive(Debug, Clone)]
pub struct IniSection {
    /// The header name as written, without spaces inside the brackets
    pub name: String,
    /// The text between the brackets as written, when it has spaces around the
    /// name; kept so an unchanged header is written back verbatim
    pub padded_name: Option<String>,
    pub properties: FoldMap<IniProperty>,
    /// Comments and blank lines before [section]
    pub leading_lines: Vec<String>,
    /// Inline comment following the `[section]` header, kept verbatim
    /// including the whitespace between `]` and `#` so a round-trip preserves
    /// the author's alignment. `None` when the header has no comment.
    pub header_comment: Option<String>,
    /// Line where [section] appears
    pub line_number: usize,
    /// Used for mark-and-sweep updates
    pub valid: bool,
}

#[derive(Debug, Clone)]
pub struct IniDocument {
    /// Sections in file order, looked up ignoring case. For node sections
    /// this order is execution order and must not be resorted - per ADR-0005
    pub sections: FoldMap<IniSection>,
    /// Comments at end of file
    pub trailing_comments: Vec<String>, 
}

#[derive(Debug)]
enum ParseState {
    BetweenSections,
    InSection(String),
}

impl IniDocument {
    /// Create a new empty IniDocument
    pub fn new() -> Self {
        IniDocument {
            sections: FoldMap::new(),
            trailing_comments: Vec::new(),
        }
    }

    /// Parses Kalix INI text. Section headers and keys are matched ignoring
    /// case, and each keeps the spelling it was written with. A section header
    /// may appear only once in a document, and a key or bare entry once in its
    /// section, in any case; a repeat is refused, naming both lines. The one exception is a repeated `[outputs]` entry, which
    /// is kept once: it names a result, and asking twice means the same thing.
    /// The repeated line is not kept in the document, so a save drops it.
    ///
    /// The comment grammar, shared with the IDE's parsers (see the website's
    /// Conventions page, "Comments"): `#` starts a comment anywhere outside
    /// double quotes, on every kind of line - blank, `[section]` header,
    /// `key = value`, continuation, and bare list item. `;` is never a
    /// comment marker (it terminates statements inside expression blocks).
    pub fn parse(content: &str) -> Result<Self, String> {
        let mut sections: FoldMap<IniSection> = FoldMap::new();
        let mut trailing_comments = Vec::new();
        let mut state = ParseState::BetweenSections;
        let mut pending_comments = Vec::new();

        let lines: Vec<&str> = content.lines().collect();
        let mut line_idx = 0;

        while line_idx < lines.len() {
            let line = lines[line_idx];
            let line_number = line_idx + 1;
            let trimmed = line.trim();

            // Split the line into its code and its inline comment (if any) up
            // front, so that a '#' comment can never masquerade as a section
            // header, a '=' in a comment can never make a key=value line, and
            // so on. `code` is what the line means; `inline_comment` is text.
            let (code, inline_comment) = match Self::find_comment_start(trimmed) {
                Some(pos) => (trimmed[..pos].trim_end(), Some(trimmed[pos..].to_string())),
                None => (trimmed, None),
            };

            // Handle empty and comment-only lines - store as leading lines
            if code.is_empty() {
                pending_comments.push(line.to_string());
                line_idx += 1;
                continue;
            }

            // Handle section headers. A line that starts with '[' is a header
            // or nothing: silently absorbing it as a list item of the previous
            // section (as once happened to '[node.x] # note') hides the error
            // far from its cause.
            if code.starts_with('[') {
                if !code.ends_with(']') || code.len() < 2 {
                    return Err(format!("Malformed section header at line {}: {}", line_number, trimmed));
                }
                let padded = &code[1..code.len()-1];
                let section_name = padded.trim().to_string();
                // A repeat would replace the earlier section and drop its properties.
                if let Some(earlier) = sections.get(&section_name) {
                    return Err(if earlier.name == section_name {
                        format!("Duplicate section header at line {}: [{}] (also defined on line {})",
                            line_number, section_name, earlier.line_number)
                    } else {
                        format!("Duplicate section header at line {}: [{}] (also defined as [{}] on line {}; section names are not case sensitive)",
                            line_number, section_name, earlier.name, earlier.line_number)
                    });
                }

                // Keep the gap between ']' and '#' so the header round-trips verbatim.
                let header_comment = inline_comment.map(|c| {
                    let gap = &trimmed[code.len()..trimmed.len() - c.len()];
                    format!("{}{}", gap, c)
                });

                sections.insert(IniSection {
                    name: section_name.clone(),
                    padded_name: (padded != section_name).then(|| padded.to_string()),
                    properties: FoldMap::new(),
                    leading_lines: pending_comments.clone(),
                    header_comment,
                    line_number,
                    valid: true,
                });

                pending_comments.clear();
                state = ParseState::InSection(section_name);
                line_idx += 1;
                continue;
            }

            // Handle properties or list items
            if let Some(eq_pos) = code.find('=') {
                // Key=value property
                let key = code[..eq_pos].trim().to_string();
                let value_part = code[eq_pos + 1..].trim();
                let inline_comment = inline_comment.map(|c| c.trim().to_string());

                let mut raw_lines = vec![line.to_string()];
                let mut comments = Vec::new();
                // Store comment for first line (Some if exists, None if not)
                comments.push(inline_comment.map(|s| s.to_string()));
                let mut joined_value = value_part.to_string();

                // Look for continuation lines
                let mut next_line_idx = line_idx + 1;
                while next_line_idx < lines.len() {
                    let next_line = lines[next_line_idx];

                    // Check if this is a continuation line (starts with whitespace)
                    if next_line.starts_with(' ') || next_line.starts_with('\t') {
                        let continued_trimmed = next_line.trim();

                        // Skip empty continuation lines
                        if continued_trimmed.is_empty() {
                            raw_lines.push(next_line.to_string());
                            comments.push(None); // Empty line has no comment
                            next_line_idx += 1;
                            continue;
                        }

                        let mut continued_value = continued_trimmed;
                        let mut line_comment = None;

                        // Check for inline comment on continuation line
                        if let Some(comment_pos) = Self::find_comment_start(continued_trimmed) {
                            line_comment = Some(continued_trimmed[comment_pos..].trim().to_string());
                            continued_value = continued_trimmed[..comment_pos].trim();
                        }

                        // Join the value (add space if both parts are non-empty)
                        if !joined_value.is_empty() && !continued_value.is_empty() {
                            joined_value.push(' ');
                        }
                        joined_value.push_str(continued_value);

                        raw_lines.push(next_line.to_string());
                        comments.push(line_comment); // Store comment (or None) for this continuation line
                        next_line_idx += 1;
                    } else {
                        break;
                    }
                }

                // Create the property
                let property = IniProperty {
                    key: key.clone(),
                    value: joined_value,
                    line_number,
                    raw_lines,
                    leading_lines: pending_comments.clone(),
                    comments,
                    valid: true,
                };

                // Add to current section. A repeated key would replace the
                // earlier value, so it is refused, as a repeated header is.
                match &state {
                    ParseState::InSection(section_name) => {
                        if let Some(section) = sections.get_mut(section_name) {
                            if let Some(earlier) = section.properties.get(&key) {
                                return Err(if earlier.key == key {
                                    format!("Duplicate key '{}' at line {} in [{}] (also defined on line {})",
                                        key, line_number, section_name, earlier.line_number)
                                } else {
                                    format!("Duplicate key '{}' at line {} in [{}] (also defined as '{}' on line {}; keys are not case sensitive)",
                                        key, line_number, section_name, earlier.key, earlier.line_number)
                                });
                            }
                            section.properties.insert(property);
                        }
                    }
                    _ => {
                        return Err(format!("Property '{}' found outside of section at line {}", key, line_number));
                    }
                }

                pending_comments.clear();
                line_idx = next_line_idx;
                continue;
            } else {
                // Handle list items (lines without = in sections like [data] or [outputs])
                match &state {
                    ParseState::InSection(section_name) => {
                        // Use the line's code as the key, empty value indicates list item.
                        // The inline comment is kept (slot 0, as for a property's first
                        // line) so a canonical rewrite of the item can carry it along.
                        let section = sections.get_mut(section_name).unwrap();
                        if let Some((earlier, earlier_key)) = section.properties.get(code).map(|p| (p.line_number, p.key.clone())) {
                            // A repeated [outputs] entry asks for a result already
                            // recorded: the first is kept and the repeat is dropped,
                            // so a save lists the result once. The comments above it
                            // stay pending and attach to whatever follows. The line
                            // itself is not carried as a comment would be: it would
                            // come back as a live entry if the first were removed.
                            // Anywhere else a repeat is refused, as a repeated key is.
                            if fold(section_name) != "outputs" {
                                return Err(if earlier_key == code {
                                    format!("Duplicate entry '{}' at line {} in [{}] (also listed on line {})",
                                        code, line_number, section_name, earlier)
                                } else {
                                    format!("Duplicate entry '{}' at line {} in [{}] (also listed as '{}' on line {}; entries are compared ignoring case)",
                                        code, line_number, section_name, earlier_key, earlier)
                                });
                            }
                            line_idx += 1;
                            continue;
                        }
                        let property = IniProperty {
                            key: code.to_string(),
                            value: String::new(),  // Empty value for list items
                            line_number,
                            raw_lines: vec![line.to_string()],
                            leading_lines: pending_comments.clone(),
                            comments: vec![inline_comment.map(|c| c.trim().to_string())],
                            valid: true,
                        };

                        section.properties.insert(property);
                        pending_comments.clear();
                        line_idx += 1;
                        continue;
                    }
                    _ => {
                        return Err(format!("List item found outside of section at line {}: {}", line_number, line));
                    }
                }
            }

        }

        // Any remaining comments become trailing comments
        trailing_comments.extend(pending_comments);

        Ok(IniDocument {
            sections,
            trailing_comments,
        })
    }

    fn find_comment_start(line: &str) -> Option<usize> {
        // Find the first # that's not inside quotes
        let mut in_quotes = false;
        let mut escape_next = false;

        for (i, ch) in line.char_indices() {
            if escape_next {
                escape_next = false;
                continue;
            }

            match ch {
                '\\' => escape_next = true,
                '"' => in_quotes = !in_quotes,
                '#' if !in_quotes => return Some(i),
                _ => {}
            }
        }

        None
    }

    /// Set a property value in a section
    /// Creates the section and/or property if it doesn't exist
    /// Updates the value while preserving line numbers for unchanged properties
    /// The section header and key take the caller's spelling; an existing
    /// property keeps its place and comments
    /// Marks both section and property as valid
    /// Returns a mutable reference to the section for further modifications
    pub fn set_property(&mut self, section_name: &str, key: &str, new_value: &str) -> &mut IniSection {
        if !self.sections.contains_key(section_name) {
            self.sections.insert(IniSection::new(section_name));
        }
        let section = self.sections.get_mut(section_name).unwrap();
        section.respell(section_name);
        section.valid = true;

        if let Some(property) = section.properties.get_mut(key) {
            // Update existing property - preserve line_number and comments
            property.key = key.to_string();
            property.value = new_value.to_string();
            property.raw_lines.clear(); // Clear raw_lines to indicate this was modified
            property.valid = true;
        } else {
            let mut property = IniProperty::new(key);
            property.value = new_value.to_string();
            section.properties.insert(property);
        }

        section
    }

    /// Get a property value from a section
    pub fn get_property(&self, section_name: &str, key: &str) -> Option<&str> {
        self.sections.get(section_name)
            .and_then(|section| section.properties.get(key))
            .map(|property| property.value.as_str())
    }

    /// Section names as written, in file order
    pub fn get_section_names(&self) -> Vec<String> {
        self.sections.values().map(|s| s.name.clone()).collect()
    }

    pub fn get_section(&self, section_name: &str) -> Option<&IniSection> {
        self.sections.get(section_name)
    }

    pub fn has_section(&self, section_name: &str) -> bool {
        self.sections.contains_key(section_name)
    }

    /// Inserts `section` under its own name, replacing a section of that name
    /// (in any case) wholesale and in place, or appending it otherwise. The new
    /// section's header spelling is kept, without spaces inside the brackets.
    /// Returns a mutable reference to it.
    pub fn set_section(&mut self, mut section: IniSection) -> &mut IniSection {
        section.padded_name = None;
        let name = section.name.clone();
        self.sections.insert(section);
        self.sections.get_mut(&name).unwrap()
    }

    /// Removes `section_name` wholesale. Errors if the section does not exist.
    pub fn remove_section(&mut self, section_name: &str) -> Result<IniSection, String> {
        self.sections
            .shift_remove(section_name)
            .ok_or_else(|| format!("Section '{}' does not exist", section_name))
    }

    /// Mark all sections and properties as invalid
    /// Used for mark-and-sweep updates: invalidate all, update what you need, then remove invalids
    pub fn invalidate_all(&mut self) {
        for section in self.sections.values_mut() {
            section.valid = false;
            for property in section.properties.values_mut() {
                property.valid = false;
            }
        }
    }

    /// Mark an existing property (and its section) as valid without changing the value.
    /// Returns true if the property exists and was validated, false otherwise.
    pub fn validate_property(&mut self, section_name: &str, key: &str) -> bool {
        if let Some(section) = self.sections.get_mut(section_name) {
            if let Some(property) = section.properties.get_mut(key) {
                section.valid = true;
                property.valid = true;
                return true;
            }
        }
        false
    }

    /// Mark an existing section as valid without changing any properties.
    /// Returns true if the section exists and was validated, false otherwise.
    pub fn validate_section(&mut self, section_name: &str) -> bool {
        if let Some(section) = self.sections.get_mut(section_name) {
            section.valid = true;
            return true;
        }
        false
    }

    /// Remove all sections and properties marked as invalid
    /// Used after invalidate_all() and selective updates via set_property()
    pub fn remove_invalid_sections_and_properties(&mut self) {
        // Remove invalid properties from each section
        for section in self.sections.values_mut() {
            section.properties.retain(|property| property.valid);
        }

        // Remove invalid sections
        self.sections.retain(|section| section.valid);
    }

    /// Convert the IniDocument back to an INI string
    /// Uses raw_lines for unchanged properties to preserve original formatting
    /// Formats modified properties in a canonical way
    pub fn to_string(&self) -> String {
        let mut result = String::new();

        // Sort sections for consistent output
        // Iterate in insertion order (preserved by IndexMap)
        for section in &self.sections {
            // Add leading comments
            for comment in &section.leading_lines {
                result.push_str(comment);
                result.push('\n');
            }

            // Add section header
            let header = section.padded_name.as_deref().unwrap_or(&section.name);
            result.push_str(&format!("[{}]{}\n", header, section.header_comment.as_deref().unwrap_or("")));

            // Iterate properties in insertion order
            for property in &section.properties {
                let prop_name = &property.key;

                // Add leading comments before this property
                for comment in &property.leading_lines {
                    result.push_str(comment);
                    result.push('\n');
                }

                if property.raw_lines.is_empty() {
                    // Property was modified or newly created - format canonically
                    // Check if this is a list item (empty value = no key=value syntax)
                    if property.value.is_empty() {
                        // List item (no key=value syntax), carrying its inline comment
                        result.push_str(prop_name);
                        if let Some(Some(comment)) = property.comments.first() {
                            result.push_str("  ");
                            result.push_str(comment);
                        }
                        result.push('\n');
                    } else {
                        // Regular property - may be multi-line
                        let value_lines: Vec<&str> = property.value.split('\n').collect();

                        for (i, value_line) in value_lines.iter().enumerate() {
                            if i == 0 {
                                // First line: "key = value"
                                result.push_str(&format!("{} = {}", prop_name, value_line));
                            } else {
                                // Continuation lines: just the value (already indented)
                                result.push_str(value_line);
                            }

                            // Add comment if one exists for this line
                            if i < property.comments.len() {
                                if let Some(ref comment) = property.comments[i] {
                                    result.push_str("  ");  // Add spacing before comment
                                    result.push_str(comment);
                                }
                            }

                            result.push('\n');
                        }
                    }
                } else {
                    // Property unchanged - use original raw_lines
                    for raw_line in &property.raw_lines {
                        result.push_str(raw_line);
                        result.push('\n');
                    }
                }
            }
        }

        // Add trailing comments
        for comment in &self.trailing_comments {
            result.push_str(comment);
            result.push('\n');
        }

        result
    }

    /// Convert to the HashMap format expected by existing model loading code,
    /// keyed by folded names
    pub fn to_legacy_format(&self) -> HashMap<String, HashMap<String, Option<String>>> {
        let mut result = HashMap::new();

        for (section_name, section) in self.sections.iter_folded() {
            let mut section_map = HashMap::new();

            for (key, property) in section.properties.iter_folded() {
                // For list sections (inputs/outputs), use None like configparser
                // For regular properties, use Some(value)
                if property.value.is_empty() {
                    // This is a list item (empty value)
                    section_map.insert(key.to_string(), None);
                } else {
                    // This is a regular key=value property
                    section_map.insert(key.to_string(), Some(property.value.clone()));
                }
            }

            result.insert(section_name.to_string(), section_map);
        }

        result
    }
}

impl IniProperty {
    /// A new, empty property named `key`, with no line in a file
    pub fn new(key: &str) -> Self {
        IniProperty {
            key: key.to_string(),
            value: String::new(),
            line_number: 0,
            raw_lines: Vec::new(), // Empty indicates newly created
            leading_lines: Vec::new(),
            comments: Vec::new(),
            valid: true,
        }
    }
}

impl Named for IniProperty {
    fn written_name(&self) -> &str {
        &self.key
    }
}

impl IniSection {
    /// A new, empty section with header `name`, with no line in a file
    pub fn new(name: &str) -> Self {
        IniSection {
            name: name.trim().to_string(),
            padded_name: None,
            properties: FoldMap::new(),
            leading_lines: Vec::new(),
            header_comment: None,
            line_number: 0,
            valid: true,
        }
    }
}

impl IniSection {
    /// Sets the header to `name`, trimmed. A new spelling drops the padding as written.
    pub fn respell(&mut self, name: &str) {
        let name = name.trim();
        if self.name != name {
            self.name = name.to_string();
            self.padded_name = None;
        }
    }
}

impl Named for IniSection {
    fn written_name(&self) -> &str {
        &self.name
    }
}

impl Default for IniDocument {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn test_basic_parsing() {
        let content = r#"
[section1]
key1 = value1
key2 = value2

[section2]
key3 = value3
"#;

        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.sections.len(), 2);

        let section1 = &doc.sections["section1"];
        assert_eq!(section1.properties["key1"].value, "value1");
        assert_eq!(section1.properties["key2"].value, "value2");

        let section2 = &doc.sections["section2"];
        assert_eq!(section2.properties["key3"].value, "value3");
    }

    #[test]
    fn test_repeated_section_header_is_refused() {
        let content = "[node.a]\ninflow = 1\n\n[node.b]\ninflow = 2\n\n[node.a] # again\ninflow = 7\n";
        let err = IniDocument::parse(content).unwrap_err();
        assert_eq!(err, "Duplicate section header at line 7: [node.a] (also defined on line 1)");
    }

    #[test]
    fn test_repeated_key_in_a_section_is_refused() {
        let content = "[node.a]\ninflow = 1\nloc = 0, 0\ninflow = 2\n";
        let err = IniDocument::parse(content).unwrap_err();
        assert_eq!(err, "Duplicate key 'inflow' at line 4 in [node.a] (also defined on line 2)");
    }

    #[test]
    fn test_repeated_key_differing_in_case_is_refused() {
        // The readers match keys ignoring case, so these would be one key with one value kept.
        let err = IniDocument::parse("[node.a]\nInflow = 1\ninflow = 2\n").unwrap_err();
        assert_eq!(err, "Duplicate key 'inflow' at line 3 in [node.a] (also defined as 'Inflow' on line 2; keys are not case sensitive)");
    }

    #[test]
    fn test_repeated_data_entry_is_refused() {
        let content = "[data]\na.csv\nb.csv\na.csv\n";
        let err = IniDocument::parse(content).unwrap_err();
        assert_eq!(err, "Duplicate entry 'a.csv' at line 4 in [data] (also listed on line 2)");
    }

    #[test]
    fn test_repeated_outputs_entry_is_kept_once() {
        let content = "[outputs]\nnode.a.dsflow  # first\nnode.b.dsflow\nNode.A.dsflow\n";
        let doc = IniDocument::parse(content).unwrap();
        let keys: Vec<&str> = doc.sections["outputs"].properties.values().map(|p| p.key.as_str()).collect();
        assert_eq!(keys, vec!["node.a.dsflow", "node.b.dsflow"]);
        assert_eq!(doc.sections["outputs"].properties["node.a.dsflow"].line_number, 2);
    }

    #[test]
    fn test_repeated_outputs_entry_is_dropped_and_its_comments_kept() {
        let content = "[outputs]\nnode.a.dsflow\n# recorded again, deliberately\nnode.a.dsflow  # see above\nnode.b.dsflow\n\n[node.a]\ntype = inflow\n";
        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.to_string(),
            "[outputs]\nnode.a.dsflow\n# recorded again, deliberately\nnode.b.dsflow\n\n[node.a]\ntype = inflow\n");
        // A repeat before a header, or last in the file, leaves nothing behind
        let before_header = "[outputs]\nnode.a.dsflow\nnode.a.dsflow\n[node.a]\ntype = inflow\n";
        assert_eq!(IniDocument::parse(before_header).unwrap().to_string(), "[outputs]\nnode.a.dsflow\n[node.a]\ntype = inflow\n");
        let trailing = "[outputs]\nnode.a.dsflow\nnode.a.dsflow\n";
        assert_eq!(IniDocument::parse(trailing).unwrap().to_string(), "[outputs]\nnode.a.dsflow\n");
    }

    #[test]
    fn test_section_headers_differing_in_case_are_refused() {
        let err = IniDocument::parse("[node.a]\n[Node.A]\n").unwrap_err();
        assert_eq!(err, "Duplicate section header at line 2: [Node.A] (also defined as [node.a] on line 1; section names are not case sensitive)");
    }

    #[test]
    fn headers_and_keys_are_found_ignoring_case_and_keep_their_spelling() {
        let content = "[Kalix]\nVersion = 0.4.11\n\n[NODE.Weir]  # note\nLOC = 1, 2  # where\nType = gauge\n";
        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.get_property("kalix", "version"), Some("0.4.11"));
        assert_eq!(doc.get_property("node.weir", "loc"), Some("1, 2"));
        assert_eq!(doc.sections["node.WEIR"].name, "NODE.Weir");
        assert_eq!(doc.sections["node.weir"].properties["type"].key, "Type");
        assert_eq!(doc.get_section_names(), vec!["Kalix", "NODE.Weir"]);
        assert_eq!(doc.to_string(), content);
    }

    #[test]
    fn set_property_respells_in_place_and_keeps_comments() {
        let content = "[NODE.Weir]  # note\n# above\nLOC = 1, 2  # where\nType = gauge\n";
        let mut doc = IniDocument::parse(content).unwrap();
        doc.set_property("node.Weir", "loc", "3, 4");
        assert_eq!(doc.to_string(), "[node.Weir]  # note\n# above\nloc = 3, 4  # where\nType = gauge\n");
    }

    #[test]
    fn set_section_replaces_in_place_with_the_new_spelling() {
        let mut doc = IniDocument::parse("[node.a]\nx = 1\n[node.b]\nx = 2\n").unwrap();
        let patch = IniDocument::parse("[NODE.A]\ny = 3\n").unwrap();
        for section in patch.sections {
            doc.set_section(section);
        }
        assert_eq!(doc.to_string(), "[NODE.A]\ny = 3\n[node.b]\nx = 2\n");
        assert!(doc.remove_section("Node.B").is_ok());
        assert_eq!(doc.get_section_names(), vec!["NODE.A"]);
    }

    #[test]
    fn repeated_outputs_entry_in_any_case_header_is_kept_once() {
        let doc = IniDocument::parse("[Outputs]\nnode.a.dsflow\nNode.A.dsflow\n").unwrap();
        assert_eq!(doc.to_string(), "[Outputs]\nnode.a.dsflow\n");
    }

    #[test]
    fn test_line_continuation() {
        let content = r#"
[node.test]
params = 0.01, 40.0, 23.0,
         0.009, 0.043, 130.0,
         0.01, 0.063, 1.0
"#;

        let doc = IniDocument::parse(content).unwrap();
        let section = &doc.sections["node.test"];
        let property = &section.properties["params"];

        assert_eq!(property.value, "0.01, 40.0, 23.0, 0.009, 0.043, 130.0, 0.01, 0.063, 1.0");
        assert_eq!(property.raw_lines.len(), 3);
        assert_eq!(property.line_number, 3);
    }

    #[test]
    fn test_comments() {
        let content = r#"
# Leading comment
[section1]
key1 = value1  # Inline comment
key2 = value2,  # First part
       value3   # Second part
"#;

        let doc = IniDocument::parse(content).unwrap();
        let section = &doc.sections["section1"];

        assert_eq!(section.leading_lines.len(), 2);
        assert_eq!(section.leading_lines[0], ""); // Blank line at start
        assert_eq!(section.leading_lines[1], "# Leading comment");

        let prop1 = &section.properties["key1"];
        assert_eq!(prop1.comments.len(), 1);
        assert_eq!(prop1.comments[0], Some("# Inline comment".to_string()));

        let prop2 = &section.properties["key2"];
        assert_eq!(prop2.value, "value2, value3");
        assert_eq!(prop2.comments.len(), 2);
        assert_eq!(prop2.comments[0], Some("# First part".to_string()));
        assert_eq!(prop2.comments[1], Some("# Second part".to_string()));
    }

    #[test]
    fn test_actual_model_file() {
        let path = "./kalixide/example_models/model_with_every_node_type.ini";
        if let Ok(content) = std::fs::read_to_string(path) {
            let start = Instant::now();
            let doc = IniDocument::parse(&content).unwrap();
            let duration = start.elapsed();

            println!("Parsed {} sections in {:?}", doc.sections.len(), duration);

            // Verify compatibility with legacy format
            let legacy = doc.to_legacy_format();
            assert!(legacy.contains_key("kalix"));
            assert!(legacy.contains_key("data"));
            assert!(legacy.contains_key("outputs"));

            // Check a node was parsed correctly
            if let Some(node2) = legacy.get("node.node2_sacramento") {
                assert_eq!(node2.get("type"), Some(&Some("sacramento".to_string())));
                assert!(node2.get("params").is_some());
            }
        }
    }

    #[test]
    fn test_large_model_file() {
        let path = "./src/tests/example_models/3/model_500_nodes.ini";
        if let Ok(content) = std::fs::read_to_string(path) {
            let start = Instant::now();
            let doc = IniDocument::parse(&content).unwrap();
            let duration = start.elapsed();

            println!("Parsed {} sections in {:?}", doc.sections.len(), duration);
            assert!(doc.sections.len() > 400); // Should have many nodes

            // Test performance - should be very fast
            assert!(duration.as_millis() < 200); // Should parse in under 200ms
        }
    }

    #[test]
    fn test_legacy_format_conversion() {
        let content = r#"
[kalix]
version = 0.0.1

[node.test]
type = inflow
params = 1.0, 2.0, 3.0
"#;

        let doc = IniDocument::parse(content).unwrap();
        let legacy = doc.to_legacy_format();

        assert_eq!(legacy.len(), 2);
        assert_eq!(legacy["kalix"]["version"], Some("0.0.1".to_string()));
        assert_eq!(legacy["node.test"]["type"], Some("inflow".to_string()));
        assert_eq!(legacy["node.test"]["params"], Some("1.0, 2.0, 3.0".to_string()));
    }

    #[test]
    fn test_set_property() {
        let content = r#"
[node.test]
type = gr4j
params = 100.0, 2.0, 50.0, 0.5
"#;

        let mut doc = IniDocument::parse(content).unwrap();

        // Test updating existing property
        doc.set_property("node.test", "params", "200.0, 3.0, 60.0, 0.6");
        assert_eq!(doc.get_property("node.test", "params"), Some("200.0, 3.0, 60.0, 0.6"));

        // Verify raw_lines was cleared (indicates modification)
        let section = &doc.sections["node.test"];
        let property = &section.properties["params"];
        assert!(property.raw_lines.is_empty());
        assert_eq!(property.line_number, 4); // Original line number preserved

        // Test adding new property to existing section
        doc.set_property("node.test", "new_param", "42");
        assert_eq!(doc.get_property("node.test", "new_param"), Some("42"));

        // Test creating new section with property
        doc.set_property("node.new_node", "type", "inflow");
        assert_eq!(doc.get_property("node.new_node", "type"), Some("inflow"));

        // Verify unchanged property still has raw_lines
        let type_property = &doc.sections["node.test"].properties["type"];
        assert!(!type_property.raw_lines.is_empty()); // Not modified, should have raw_lines
        assert_eq!(type_property.value, "gr4j");
    }

    #[test]
    fn test_get_property() {
        let content = r#"
[section1]
key1 = value1
key2 = value2
"#;

        let doc = IniDocument::parse(content).unwrap();

        assert_eq!(doc.get_property("section1", "key1"), Some("value1"));
        assert_eq!(doc.get_property("section1", "key2"), Some("value2"));
        assert_eq!(doc.get_property("section1", "nonexistent"), None);
        assert_eq!(doc.get_property("nonexistent", "key1"), None);
    }

    #[test]
    fn test_comment_preservation_on_multiline_property() {
        let content = r#"
[node.catchment]
params = 100.0, 2.0, 50.0,  # Production store capacity
         0.5, 0.8,          # Groundwater exchange
         200.0              # Routing store capacity
"#;

        let mut doc = IniDocument::parse(content).unwrap();

        // Verify original parsing captured comments
        let section = &doc.sections["node.catchment"];
        let property = &section.properties["params"];
        assert_eq!(property.comments.len(), 3);
        assert_eq!(property.comments[0], Some("# Production store capacity".to_string()));
        assert_eq!(property.comments[1], Some("# Groundwater exchange".to_string()));
        assert_eq!(property.comments[2], Some("# Routing store capacity".to_string()));

        // Modify to a new multi-line value (3 lines, same as original)
        let new_value = "150.0, 3.0, 60.0,\n         0.7, 1.2,\n         250.0";
        doc.set_property("node.catchment", "params", new_value);

        // Convert back to string
        let output = doc.to_string();

        // Verify all three comments are preserved on their respective lines
        assert!(output.contains("150.0, 3.0, 60.0,  # Production store capacity"));
        assert!(output.contains("0.7, 1.2,  # Groundwater exchange"));
        assert!(output.contains("250.0  # Routing store capacity"));
    }

    #[test]
    fn test_comment_preservation_fewer_lines_than_comments() {
        let content = r#"
[node.test]
params = 100.0, 2.0,  # First comment
         50.0,        # Second comment
         0.5          # Third comment
"#;

        let mut doc = IniDocument::parse(content).unwrap();

        // Modify to a value with only 2 lines (fewer than the 3 comments)
        let new_value = "200.0, 4.0,\n         75.0";
        doc.set_property("node.test", "params", new_value);

        let output = doc.to_string();

        // First two comments should be preserved
        assert!(output.contains("200.0, 4.0,  # First comment"));
        assert!(output.contains("75.0  # Second comment"));

        // Third comment should be discarded (not appear in output)
        let param_section = output.split("[node.test]").nth(1).unwrap();
        let param_section = param_section.split("\n\n").next().unwrap(); // Get just this section
        assert_eq!(param_section.matches("# Third comment").count(), 0);
    }

    #[test]
    fn test_comment_preservation_more_lines_than_comments() {
        let content = r#"
[node.test]
params = 100.0, 2.0,  # First comment
         50.0         # Second comment
"#;

        let mut doc = IniDocument::parse(content).unwrap();

        // Modify to a value with 3 lines (more than the 2 comments)
        let new_value = "200.0, 4.0,\n         75.0,\n         1.5";
        doc.set_property("node.test", "params", new_value);

        let output = doc.to_string();

        // First two lines should have comments, third line should not
        assert!(output.contains("200.0, 4.0,  # First comment"));
        assert!(output.contains("75.0,  # Second comment"));
        assert!(output.contains("1.5\n")); // Third line with no comment
    }

    // --- Comment grammar: '#' anywhere outside quotes, on every kind of line ---

    #[test]
    fn section_header_with_trailing_comment_is_a_header() {
        // Issue #142: '[node.x] # note' used to be absorbed as a list item of the
        // previous section, dragging every property below it along.
        let content = "[data]\nrain.csv\n\n[node.a]   # UAW in Bulloo\ntype = gr4j\nloc = 1, 2\n";
        let doc = IniDocument::parse(content).unwrap();

        assert_eq!(doc.get_section_names(), vec!["data", "node.a"]);
        let data = &doc.sections["data"];
        assert_eq!(data.properties.values().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["rain.csv"]);
        let node = &doc.sections["node.a"];
        assert_eq!(node.header_comment.as_deref(), Some("   # UAW in Bulloo"));
        assert_eq!(node.properties["type"].value, "gr4j");
        assert_eq!(node.properties["loc"].value, "1, 2");
        assert_eq!(node.line_number, 4);
    }

    #[test]
    fn section_header_comment_round_trips_verbatim() {
        let content = "[node.a]      # aligned\ntype = gr4j\n[node.b]\ntype = gauge\n";
        let mut doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.to_string(), content);

        // Editing a property must not disturb the header's comment.
        doc.set_property("node.a", "type", "sacramento");
        assert!(doc.to_string().starts_with("[node.a]      # aligned\ntype = sacramento\n"));
    }

    #[test]
    fn section_header_comment_may_contain_brackets_and_equals() {
        let content = "[node.a] # see [node.b], x = 1\ntype = gr4j\n";
        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.get_section_names(), vec!["node.a"]);
        assert_eq!(doc.get_property("node.a", "type"), Some("gr4j"));
    }

    #[test]
    fn malformed_section_header_is_an_error() {
        for bad in ["[node.a\ntype = gr4j\n", "[node.a] trailing junk\n", "[\n"] {
            let err = IniDocument::parse(bad).unwrap_err();
            assert!(err.starts_with("Malformed section header at line 1"), "{bad:?} -> {err}");
        }
    }

    #[test]
    fn list_item_inline_comment_is_not_part_of_the_key() {
        let content = "[outputs]\nnode.a.dsflow # gauge flow\nnode.b.dsflow\n";
        let doc = IniDocument::parse(content).unwrap();
        let outputs = &doc.sections["outputs"];

        assert_eq!(outputs.properties.values().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["node.a.dsflow", "node.b.dsflow"]);
        assert_eq!(outputs.properties["node.a.dsflow"].comments, vec![Some("# gauge flow".to_string())]);
        assert_eq!(outputs.properties["node.b.dsflow"].comments, vec![None]);

        let legacy = doc.to_legacy_format();
        assert_eq!(legacy["outputs"]["node.a.dsflow"], None);

        // Unchanged items round-trip verbatim; a rewritten item keeps its comment.
        assert_eq!(doc.to_string(), content);
        let mut doc = doc;
        doc.set_property("outputs", "node.a.dsflow", "");
        assert_eq!(doc.to_string(), "[outputs]\nnode.a.dsflow  # gauge flow\nnode.b.dsflow\n");
    }

    #[test]
    fn list_item_comment_containing_equals_is_still_a_list_item() {
        let content = "[outputs]\nnode.a.dsflow # flow = big\n";
        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.sections["outputs"].properties.values().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["node.a.dsflow"]);
    }

    #[test]
    fn hash_inside_quotes_is_not_a_comment() {
        let content = "[data]\n\"weird # name.csv\"\nalias = \"a # b\" # real comment\n";
        let doc = IniDocument::parse(content).unwrap();
        let data = &doc.sections["data"];
        assert!(data.properties.contains_key("\"weird # name.csv\""));
        assert_eq!(data.properties["alias"].value, "\"a # b\"");
        assert_eq!(data.properties["alias"].comments, vec![Some("# real comment".to_string())]);
    }

    #[test]
    fn semicolon_is_not_a_comment_marker() {
        // ';' terminates statements in expression blocks; it never starts a comment.
        let content = "[node.a]\nexpr = { x = 1; x + 1 }\n";
        let doc = IniDocument::parse(content).unwrap();
        assert_eq!(doc.get_property("node.a", "expr"), Some("{ x = 1; x + 1 }"));
    }

    #[test]
    fn test_property_leading_lines() {
        let content = r#"
[section1]
# This is a leading comment for param1
# It spans multiple lines
param1 = 100

# Leading comment for param2
param2 = 200
"#;

        let doc = IniDocument::parse(content).unwrap();
        let section = &doc.sections["section1"];

        // Check param1 leading comments
        let param1 = &section.properties["param1"];
        assert_eq!(param1.leading_lines.len(), 2);
        assert_eq!(param1.leading_lines[0], "# This is a leading comment for param1");
        assert_eq!(param1.leading_lines[1], "# It spans multiple lines");
        assert_eq!(param1.value, "100");

        // Check param2 leading comments
        let param2 = &section.properties["param2"];
        assert_eq!(param2.leading_lines.len(), 2);
        assert_eq!(param2.leading_lines[0], ""); // Blank line between param1 and param2
        assert_eq!(param2.leading_lines[1], "# Leading comment for param2");
        assert_eq!(param2.value, "200");

        // Verify round-trip preserves leading comments
        let output = doc.to_string();
        assert!(output.contains("# This is a leading comment for param1"));
        assert!(output.contains("# It spans multiple lines"));
        assert!(output.contains("# Leading comment for param2"));
    }
}