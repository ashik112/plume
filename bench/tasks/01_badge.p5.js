function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#2b6cb0');
  circle(200, 200, 300);
  fill('#f6c445');
  star(210.5, 205, 110, 46, 5, PI);
  noFill();
  stroke(255);
  strokeWeight(4);
  circle(200, 200, 264);
  noLoop();
}

function star(x, y, outer, inner, points, rotation) {
  beginShape();
  for (let i = 0; i < points * 2; i++) {
    const r = i % 2 === 0 ? outer : inner;
    const a = rotation + (i * PI) / points;
    vertex(x + r * cos(a), y + r * sin(a));
  }
  endShape(CLOSE);
}
