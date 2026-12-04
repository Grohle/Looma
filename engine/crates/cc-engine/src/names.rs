//! The names the engine gives to what it makes (a block's pieces, a new fabric, an untitled
//! garment), in the language the person works in. They are ordinary names from then on: stored in
//! the project as they were written, and never translated again.

const NAMES: &[(&str, &str)] = &[
    ("Untitled", "Sin título"),
    ("Fabric", "Tejido"),
    ("Pattern", "Patrón"),
    ("Rectangle", "Rectángulo"),
    ("Ellipse", "Elipse"),
    ("Object", "Objeto"),
    ("Colourway", "Color"),
    ("Sizes", "Tallas"),
    ("Measure", "Medida"),
    ("Folder", "Carpeta"),
    ("Version", "Versión"),
    ("Spiral", "Espiral"),
    ("Front", "Delantero"),
    ("Back", "Espalda"),
    ("Left sleeve", "Manga izquierda"),
    ("Right sleeve", "Manga derecha"),
    ("Skirt front", "Falda delantera"),
    ("Skirt back", "Falda trasera"),
    ("Dress front", "Vestido delantero"),
    ("Dress back", "Vestido espalda"),
    ("Left front leg", "Delantero izquierdo"),
    ("Left back leg", "Trasero izquierdo"),
    ("Right front leg", "Delantero derecho"),
    ("Right back leg", "Trasero derecho"),
    ("Cotton", "Algodón"),
    ("Jersey", "Punto"),
    ("Denim", "Vaquero"),
    ("Silk", "Seda"),
    ("Linen", "Lino"),
    ("Wool", "Lana"),
    ("Leather", "Cuero"),
    ("Chiffon", "Gasa"),
    ("Canvas", "Loneta"),
    ("Satin", "Satén"),
    ("Fleece", "Forro polar"),
    ("Lycra", "Licra"),
    ("Movement", "Movimiento"),
    ("Button", "Botón"),
    ("Buttonhole", "Ojal"),
    ("Snap", "Broche"),
    ("Topstitch", "Pespunte"),
    ("Zipper", "Cremallera"),
    ("Piping", "Vivo"),
    ("Binding", "Ribete"),
    ("Puckering", "Frunce"),
    ("Glue", "Pegado"),
    ("Volume", "Volumen"),
    ("Roll", "Rollo"),
    ("Remnant", "Retal"),
    ("Ring", "Anilla"),
    ("D-ring", "Anilla en D"),
    ("Square ring", "Anilla cuadrada"),
    ("Strap slider", "Pasador de correa"),
    ("Buckle", "Hebilla"),
    ("Hook", "Gancho"),
    ("Eyelet", "Ojete"),
    ("Cord lock", "Tope de cordón"),
    ("Bead", "Cuenta"),
    ("Toggle", "Muletilla"),
    ("Lacing", "Cordón"),
    ("Front left", "Delantero izdo."),
    ("Front right", "Delantero dcho."),
    ("Back left", "Espalda izda."),
    ("Back right", "Espalda dcha."),
    ("Side left", "Costado izdo."),
    ("Side right", "Costado dcho."),
    ("Area", "Zona"),
    ("Bodice front", "Cuerpo delantero"),
    ("Bodice back", "Cuerpo espalda"),
    ("Collar", "Cuello"),
    ("Waistband", "Cinturilla"),
    ("Line", "Línea"),
    ("Tape", "Cinta"),
    ("Sketch", "Boceto"),
    ("Draft", "Boceto de mesa"),
    ("Edge Paint", "Pintura de cantos"),
    ("Seam Tape", "Cinta de costura"),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    pub fn from_key(key: &str) -> Option<Language> {
        match key {
            "en" => Some(Language::English),
            "es" => Some(Language::Spanish),
            _ => None,
        }
    }

    /// One of the engine's own names in this language, whichever language it was given in. Any
    /// other text comes back as it is.
    pub fn name(self, name: &str) -> &str {
        match NAMES.iter().find(|(en, es)| *en == name || *es == name) {
            Some((en, _)) if self == Language::English => en,
            Some((_, es)) => es,
            None => name,
        }
    }

    /// One of two texts written where they are used.
    pub fn pick<'a>(self, en: &'a str, es: &'a str) -> &'a str {
        match self {
            Language::English => en,
            Language::Spanish => es,
        }
    }

    pub fn copy_of(self, name: &str) -> String {
        match self {
            Language::English => format!("{name} copy"),
            Language::Spanish => format!("{name} copia"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_go_both_ways_and_are_told_apart() {
        for (i, (en, es)) in NAMES.iter().enumerate() {
            assert_eq!(Language::Spanish.name(en), *es);
            assert_eq!(Language::English.name(es), *en);
            for (other_en, other_es) in &NAMES[i + 1..] {
                assert!(en != other_en && es != other_es && en != other_es && es != other_en, "{en}");
            }
        }
        assert_eq!(Language::Spanish.name("Bolsillo"), "Bolsillo");
    }

    #[test]
    fn every_trim_the_engine_names_is_named_in_spanish_too() {
        // The words new trims and their pieces are numbered after: puckering and glue were once named
        // in English whatever the language.
        for word in ["Piping", "Binding", "Puckering", "Glue", "Volume", "Lacing"] {
            assert_ne!(Language::Spanish.name(word), word, "{word}");
        }
    }
}
