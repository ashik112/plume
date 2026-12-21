from manim import *

config.background_color = WHITE
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        teeth = [
            Rectangle(width=44 / 50, height=60 / 50).move_to(px(200, 75)).rotate(i * TAU / 12, about_point=px(200, 200))
            for i in range(12)
        ]
        body = Union(Circle(radius=110 / 50).move_to(px(200, 200)), *teeth)
        gear = Difference(
            body,
            Circle(radius=45 / 50).move_to(px(200, 200)),
            color=ManimColor('#4a5568'),
            fill_opacity=1,
            stroke_width=0,
        )
        self.add(gear)
