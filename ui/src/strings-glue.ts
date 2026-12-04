// The words of glue: a piece bonded to another over an area. Part of the table in strings.ts.

export const GLUE_STRINGS = {
  'trimTool.glue': ['Glue', 'Pegar'],
  'trimHelp.glue': ['Lay a piece over another on the table, then click it, or a closed shape inside it: it is glued there and follows the other in the fitting room.', 'Pon una pieza sobre otra en la mesa y haz clic en ella, o en una figura cerrada dentro: queda pegada ahí y sigue a la otra en el probador.'],
  'glue.of': ['{piece} on {base}', '{piece} sobre {base}'],
  'glue.whole': ['All of the piece is glued.', 'Toda la pieza está pegada.'],
  'glue.shape': ['A closed shape inside the piece is glued.', 'Una figura cerrada dentro de la pieza está pegada.'],
  'glue.strength': ['Strength', 'Firmeza'],
  'glue.strengthHint': ['How firmly the two hold together.', 'Con qué firmeza se sujetan las dos.'],
  'glue.thickness': ['Thickness', 'Grosor'],
  'glue.thicknessHint': ['What the glue adds between the two.', 'Lo que el pegado añade entre las dos.'],
  'glue.area': ['Glued area', 'Zona pegada'],
  'glue.areaHint': ['Moving or turning the piece on the table moves where it is glued too.', 'Mover o girar la pieza en la mesa mueve también dónde está pegada.'],
  'glue.flip.horizontal': ['Flipped left for right', 'Volteado izquierda y derecha'],
  'glue.flip.vertical': ['Flipped top for bottom', 'Volteado arriba y abajo'],
  'glue.delete': ['Unglue', 'Despegar'],
} as const satisfies Record<string, readonly [string, string]>;
