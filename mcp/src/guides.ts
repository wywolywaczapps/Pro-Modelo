// How to build kinds of things well. Techniques only: the AI models everything itself.
const skin = `Working pattern in python:
import real
P = real.proportions('...')['size']                       # real numbers first
paint = real.mat('#20384f', .4, .2); dark = real.mat('#0a0a0b', 0, .7)
W = [(y, half width), ...]; H = [(y, height), ...]         # the outline from above and from the side
rows = []
for y in ys: w, h = real.follow(W, y), real.follow(H, y); rows.append([(0, y, low), (w * .9, y, low), (w, y, ...), ..., (0, y, h)])
body = real.loft('Body', rows, paint, mirror=True)
real.cut(body, outline, 'X', material=dark)                 # openings
s = real.on(body)                                           # make it after the cuts, once
s.seam(...); s.panel(...); s.trim(...); s.bolts(...)
Give every section the same number of points, and use 60 to 140 sections, closer together where the shape bends. Put two rows close together to make a crisp crease.`;

export const GUIDES: Record<string, string> = {
  vehicle: `Vehicles
1. Proportions decide everything. Take length, width, height, wheelbase, track, tire size, overhangs, hood height, beltline and where the windshield starts from proportions, and write them as constants at the top. Place the wheels first and hang the body on them. The usual mistakes: hood too long, cabin too far back, wheels too small, body too high off the ground, windows too tall. Compare before detailing.
2. Inside out. Ladder frame or floor pan with pressed ribs, axles or control arms, springs and dampers, drive shaft, exhaust with muffler. Engine: block, heads, covers, intake runners, headers, pulleys with a belt, hoses, radiator, fan, battery, tanks, washer bottle, cables. Cabin: floor, seats with separate bolsters and headrests, dash, vents, screen, wheel with spokes, console, belts, mirror.
3. Skin. One seamless real.body for the whole car, roof included, from 7 to 9 guide lines: sill, lower door, middle, shoulder crease, beltline, roof edge, roof middle. Then take the doors, hood, tailgate and glass out of it with split, so every gap is real and every panel follows the same curve. Never set a cabin box on top of a body box. The side is never flat: rocker, a hollow above it, a shoulder crease, then it turns in. Seen from above the nose and tail are round: push the corners back by about 0.15 to 0.3. Cut wheel arches a little larger than the tire, the engine bay, the cabin and the lamp and grille openings, so there is real depth behind them.
4. Glass and roof. The windshield starts close to the hood's back edge, leans 28 to 32 degrees from flat on a car and a little steeper on an SUV, and reaches almost to the roof: more than 6 cm of paint above it looks like a forehead. Split the glass with a sink of 5 to 7 mm, put black trim around it, keep pillars thin. A black roof, roof rails and a small spoiler make it modern.
5. Hood, doors and trunk: the hood is its own sheet lying in a shallow step, with a braced inner sheet, so it can open. Doors are seams 5 to 6 mm wide that follow the surface, with handles, hinges, lock, mirror on an arm, window strip.
6. Face and tail. A flat front is the most common mistake. Build it in layers with 3 to 12 cm between them: the grille stands proud, lamps sit back in dark pockets that wrap around the corner, the bumper has deep side intakes and a lower mouth, a lip sticks out below. Grille with a frame, a dark back 10 cm behind it and separate bars or mesh; lamps as a dark housing, chrome rings, lens parts and a clear cover; bumper as a sweep that follows the nose; intakes, plate, badges, tow hooks, sensors. Give it a brand and face of your own.
7. Wheels: tire by lathe with a bulging wall and grooves, tread blocks set around it, rim as a deep barrel with a lip, spokes with real depth, nuts, drilled disc and caliper behind them.
8. Test it. Use the car op with the body, four wheels, and the hood and doors as opens, then drive over bumps and look: tires must not cut the arches at full travel, so leave 6 to 9 cm above them.
9. Paint about 0.4 metallic and 0.15 rough, glass nearly black and 0.03 rough, tires 0.9 rough. Too much chrome looks like a toy.
${skin}`,
  aircraft: `Aircraft and ships
Take span, length and height first. The fuselage or hull is one loft of 40 to 100 sections. Wings are lofts too: an airfoil outline of 16 to 24 points at root and tip, thinner, swept and twisted toward the tip, with a rounded cap. Cut out control surfaces with seams of 1 cm, add hinges and flap tracks. Engines: a lathe for the cowling with a real lip and depth, a spinner, 20 to 40 twisted blades by real.around, exhaust cone. Landing gear: strut, scissor links, brake hoses, doors, small fat tires. Skin panels are seams and rows of rivets along the frames. Windows are small: panels with a rounded outline and a frame. Add antennas, probes, lights, labels, fuel caps. For ships add deck planking, rails with posts, bollards, hatches, rigging, anchor, and a boot stripe at the waterline.
${skin}`,
  building: `Buildings
Real sizes: a storey is 2.8 to 3.2 m, a door 2.05 by 0.9, a sill at 0.9, a stair step 0.17 high and 0.28 deep, a wall 0.25 to 0.4 thick, a railing 1.0.
1. Walls are plates with thickness and holes for every opening, so windows sit back 10 to 15 cm. Never paint windows onto a wall.
2. A window is an outer frame, sash, glazing bars, glass, sill with a drip edge and a lintel. Write one function and call it for each. Doors have a frame, panels pressed in, hinges, handle, threshold, step.
3. Roof: rafters that show under the eaves, 40 to 60 cm of overhang, ridge, tiles or shingles in rows with small random turns, gutter as a sweep of a half round with brackets, downpipes, chimney with a cap and flashing.
4. What makes it real: plinth, corner stones, cornice as a sweep, balcony with a railing, lamps, vents, cables, house number, mailbox, steps, paving, planting against the wall.
5. Use the texture op for brick, plaster, wood and tiles, with repeat set to the real size.
6. Inside, if it can be seen: floors, skirting, stairs, furniture, a lamp that glows.
Put repeated parts such as tiles and bricks into one mesh with bmesh or real.join.`,
  creature: `Animals, people and creatures
Use the sculpt op for the body, not python: one sculpt of 40 to 90 shapes at detail 130 or more.
1. Measure first: heads tall for a person, shoulder height and body length for an animal. Draw the skeleton in your mind, then lay muscles over it: ribcage, belly tucked up behind it, hips, shoulder blades, thigh, a thin shin, the heel high off the ground on dogs, cats and horses.
2. Head: skull, brow, cheek, muzzle, jaw as separate shapes, eye sockets cut in, nostrils and mouth cut. Eyes are separate glossy balls with an iris, pupil, a wet rim and lids from the sculpt. Teeth, tongue, claws and horns are lofts and sweeps that taper.
3. Break the symmetry: turn the head, shift the weight, stagger the feet.
4. Colors with Paint shapes, then fur, scales or bumps.
5. Large folds before small wrinkles. Wings: arm bones, long fingers, and a thin sheet between them that sags.
6. Give it bones with rig, named for what they are, and use act for walking, running and breathing. Look at it from the side at several times.`,
  weapon: `Props, tools and machines
Think about how it was made: milled blocks have small even bevels, cast parts are rounded with parting lines, sheet metal is thin with folded edges and pressed ribs, wood shows grain and worn corners, plastic has seams and screws.
1. Build it from the parts it can be taken apart into, each with its own material. Leave 1 to 2 mm gaps between them.
2. Bevel every hard edge. Vary it: 0.5 mm on steel, 3 mm on castings.
3. Three sizes of detail: the silhouette, then parts a hand could grab, then screws, knurling, labels, vents and wear. Leave calm areas between busy ones.
4. Grips fit a hand: 3 to 4 cm thick, 10 to 12 cm long.
5. Blades are lofts with a real edge, a fuller and a tang; gears need teeth that mesh; hoses and cables sag and end in fittings with clamps.
6. Use real.lathe for anything turned, real.plate with holes for brackets, real.around for bolt circles.`,
  furniture: `Furniture and interiors
Seat 0.45 high, table 0.75, worktop 0.9, wardrobe 2.0 to 2.3, bed 0.5, sofa 0.85 deep.
1. Wood: separate boards with 1 mm gaps, 2 to 3 mm bevels, legs that taper, rails and joints under the top, grain along each board.
2. Cushions: real.blob with power 4, or a loft that bulges, with piping as a sweep along the seam, a zip, buttons pulled in, and folds from a sheet with small waves. Never a plain box.
3. Metal frames are sweeps with rounded corners and feet with rubber pads.
4. Drawers and doors have gaps, handles, hinges and thickness. Leave one a little open.
5. Rooms need skirting, sockets, curtains with folds, a rug with thickness, books of different sizes, plants, cables and warm lamps.`,
  nature: `Trees, rocks and landscapes
1. Ground is a real.sheet with several sizes of waves: wide hills, middle bumps, small roughness. Flatten paths and shores.
2. A trunk flares into roots and its branches are sweeps that taper: each child is 0.6 to 0.7 as thick, leaves at 30 to 60 degrees, and droops under its weight. Three or four levels. Leaves are small bent planes in one mesh, thousands of them in clumps with gaps where sky shows.
3. Rocks: sculpt with cuts by turned boxes for flat faces, then bumps. Group a big one, some middle ones and many small ones, partly buried.
4. Use scatter for grass, stones and flowers, with sizes from 0.6 to 1.4, denser near trees and water.
5. Water is a flat glossy sheet slightly below the shore, with foam and wet darker ground at its edge.
6. Set lighting to a low sun, such as 17.0, so shapes show.`,
};
