// The words of lacing: a cord through holes of the pieces, itself a piece. Part of the table in strings.ts.

export const LACE_STRINGS = {
  'trimTool.lace': ['Lacing', 'Cordón'],
  'trimHelp.lace': ['Click the holes the cord goes through, in order, on the table or round them in the fitting room; click the last again, or press Enter, to lace it. A click on a cord picks its lacing.', 'Haz clic en los agujeros por los que pasa el cordón, en orden, en la mesa o junto a ellos en el probador; vuelve a hacer clic en el último, o pulsa Intro, para pasarlo. Un clic en un cordón elige su lazada.'],
  'lace.picked': ['{count} holes picked. Click the last again, or press Enter, to lace them; Esc lets go.', '{count} agujeros elegidos. Vuelve a hacer clic en el último, o pulsa Intro, para pasar el cordón; Esc los suelta.'],
  'lace.title': ['Lacing', 'Cordón'],
  'lace.cord': ['Cord', 'Cordón'],
  'lace.cordHint': ['The cord is a piece of the garment: its fabric, fineness and the rest are changed there.', 'El cordón es una pieza de la prenda: su tejido, su finura y lo demás se cambian allí.'],
  'lace.openCord': ['Select the cord', 'Seleccionar el cordón'],
  'lace.width': ['Width', 'Ancho'],
  'lace.curvature': ['Curvature', 'Curvatura'],
  'lace.curvatureHint': ['How far the cord arcs off the cloth between two holes. More keeps it clear of the cloth near it.', 'Cuánto se arquea el cordón sobre la tela entre dos agujeros. Más lo aparta de la tela cercana.'],
  'lace.tail': ['Ends', 'Extremos'],
  'lace.tailHint': ['Cord left past the first hole and the last.', 'Cordón que sobra tras el primer agujero y el último.'],
  'lace.holes': ['Holes', 'Agujeros'],
  'lace.holesHint': ['Reverse makes the cord go through that hole the other way round; it is laid again.', 'Invertir hace que el cordón pase por ese agujero en sentido contrario; se vuelve a tender.'],
  'lace.hole': ['{n}. {piece}', '{n}. {piece}'],
  'lace.up': ['Up from the back', 'Sube desde el revés'],
  'lace.down': ['Down from the face', 'Baja desde el derecho'],
  'lace.reverse': ['Reverse', 'Invertir'],
  'lace.count': ['{count} holes', '{count} agujeros'],
  'lace.delete': ['Delete lacing and cord', 'Eliminar lazada y cordón'],
} as const satisfies Record<string, readonly [string, string]>;
