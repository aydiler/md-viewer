# Fitting a damped oscillator

The free fit settles on a light damping rate $\gamma = 0.32\,\mathrm{s}^{-1}$ and a natural frequency $\omega_0 = \sqrt{\omega^2 + \gamma^2} \approx 2.12\,\mathrm{rad/s}$, which gives a quality factor $Q = \omega_0 / 2\gamma \approx 3.3$. The model is

$$x(t) = A\,e^{-\gamma t}\cos(\omega t + \varphi), \qquad \omega = \sqrt{\omega_0^2 - \gamma^2}$$

| Model | $\chi^2$ (60 points) | $\gamma$ (1/s) | $\omega_0$ (rad/s) | $Q$ |
| --- | --- | --- | --- | --- |
| Undamped | 412.6 | — | 2.10 | ∞ |
| Damped | 57.3 | 0.32 | 2.12 | 3.3 |

![The damped model against the 60 measured points, and the residuals](figures/fit.png)

## Energy decay

The energy falls as $E(t) = E_0\,e^{-2\gamma t}$.

## Goodness of fit

$$\chi^2 = \sum_{i=1}^{60} \frac{\left(x_i - x(t_i)\right)^2}{\sigma^2}$$
