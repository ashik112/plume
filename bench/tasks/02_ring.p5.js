function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();
  fill('#e4572e');
  beginShape();
  for (let a = 0; a < TWO_PI; a += 0.02) vertex(200 + 150 * cos(a), 200 + 150 * sin(a));
  beginContour();
  for (let a = TWO_PI; a > 0; a -= 0.02) vertex(200 + 90 * cos(a), 200 + 90 * sin(a));
  endContour();
  endShape(CLOSE);
  fill('#29335c');
  circle(200, 200, 80);
  noLoop();
}
