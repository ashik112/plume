function setup() {
  createCanvas(400, 400);
  background(255);
  noStroke();

  const tile = drawingContext.createLinearGradient(50, 50, 350, 350);
  tile.addColorStop(0, '#7b2ff7');
  tile.addColorStop(1, '#f107a3');
  drawingContext.fillStyle = tile;
  rect(50, 50, 300, 300, 64);

  fill(255);
  beginShape();
  vertex(220, 70);
  vertex(120, 220);
  vertex(190, 220);
  vertex(170, 330);
  vertex(280, 170);
  vertex(210, 170);
  vertex(240, 70);
  endShape(CLOSE);
  noLoop();
}
