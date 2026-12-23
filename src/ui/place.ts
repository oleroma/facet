// Where labels go on the screen.

/** How far right of and below the pointer a readout sits, in pixels, so neither covers the other. */
const RIGHT = 16, BELOW = 18

/** The style that puts a readout beside the pointer. Preact 11 sets plain numbers without a unit, which browsers ignore. */
export const besidePointer = (x: number, y: number) => ({ left: `${x + RIGHT}px`, top: `${y + BELOW}px` })
