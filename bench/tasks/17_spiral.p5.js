function setup() {
  createCanvas(400, 400);
  background('#03045e');
  noStroke();
  fill('#ffd60a');
  for (let i = 0; i < 60; i++) {
    const r = 14 * sqrt(i + 1);
    const a = radians(i * 137.5);
    star(200 + r * cos(a), 200 + r * sin(a), 9, 4, 5);
  }
  noLoop();
}

function star(x, y, outer, inner, points) {
  beginShape();
  for (let i = 0; i < points * 2; i++) {
    const r = i % 2 === 0 ? outer : inner;
    const a = -HALF_PI + (i * PI) / points;
    vertex(x + r * cos(a), y + r * sin(a));
  }
  endShape(CLOSE);
}
