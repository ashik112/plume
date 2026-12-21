function setup() {
  createCanvas(400, 400);
  background('#dfe7fd');
  noStroke();
  fill('#555b6e');
  rect(188, 280, 24, 120);
  fill('#22223b');
  rect(140, 20, 120, 280, 24);
  const lights = [
    [70, '#e63946'],
    [160, '#f4a261'],
    [250, '#2a9d8f'],
  ];
  for (const [y, c] of lights) {
    fill(c);
    circle(200, y, 64);
  }
  noLoop();
}
