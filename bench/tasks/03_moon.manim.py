from manim import *

config.background_color = ManimColor('#14213d')
config.frame_width = 8
config.frame_height = 8


def px(x, y):
    return np.array([(x - 200) / 50, (200 - y) / 50, 0])


class Task(Scene):
    def construct(self):
        moon = Difference(
            Circle(radius=120 / 50).move_to(px(200, 200)),
            Circle(radius=110 / 50).move_to(px(250, 165)),
            color=ManimColor('#fca311'),
            fill_opacity=1,
            stroke_width=0,
        )
        self.add(moon)
        for x, y in [(320, 90), (340, 260), (290, 320), (90, 80), (60, 300)]:
            star = Circle(radius=5 / 50, color=WHITE, fill_opacity=1, stroke_width=0).move_to(px(x, y))
            self.add(star)
