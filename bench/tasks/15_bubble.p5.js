function setup() {
  createCanvas(400, 400);
  background(255);
  fill('#f1faee');
  stroke('#1d3557');
  strokeWeight(6);
  strokeJoin(ROUND);
  beginShape();
  corner(80, 110, 30, PI);
  corner(320, 110, 30, -HALF_PI);
  corner(320, 230, 30, 0);
  vertex(170, 260);
  vertex(110, 320);
  vertex(118.57, 260);
  corner(80, 230, 30, HALF_PI);
  endShape(CLOSE);
  noLoop();
}

function corner(cx, cy, r, start) {
  for (let i = 0; i <= 8; i++) {
    const a = start + (i / 8) * HALF_PI;
    vertex(cx + r * cos(a), cy + r * sin(a));
  }
}
