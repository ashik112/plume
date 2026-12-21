function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  const slices = [
    [-90, 20, '#ef476f'],
    [20, 110, '#ffd166'],
    [110, 200, '#06d6a0'],
    [200, 270, '#118ab2'],
  ];
  for (const [start, end, c] of slices) {
    fill(c);
    arc(200, 200, 300, 300, radians(start), radians(end), PIE);
  }
  noLoop();
}
