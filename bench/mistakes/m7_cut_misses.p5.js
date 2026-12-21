function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#e63946');
  beginShape();
  for (let a = 0; a < TWO_PI; a += 0.02) vertex(200 + 120 * cos(a), 200 + 120 * sin(a));
  beginContour();
  for (let a = TWO_PI; a > 0; a -= 0.02) vertex(500 + 60 * cos(a), 200 + 60 * sin(a));
  endContour();
  endShape(CLOSE);
  noLoop();
}
