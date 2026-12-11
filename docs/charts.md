# Charts in Markdown

A fenced code block with the `chart` info string holds a G2-compatible JSON spec
and renders as a live chart in both the TUI and GUI previews. Hover for tooltips, click a legend
item to filter. Clicking or dragging a chart never takes the keyboard: the keyboard-mode badge at
its top right (shown while the pointer is on it) enters keyboard mode, where the wheel, arrows,
Enter and +/- go to the chart; the badge, Esc or a click elsewhere leaves it. A chart is a plain figure in the text flow (no header, buttons or border);
only a spec error shows an inline error box naming the file or spec and the reason.

Writing charts (patterns, expressions, sizes, common mistakes): see
[`chart-authoring.md`](chart-authoring.md). Check a file with
`~/.gsdv/hooks/chart-check file.md --render`.

## Bar

```chart
{
  "type": "interval",
  "title": "Game sales",
  "height": 224,
  "data": [
    {
      "genre": "Sports",
      "sold": 275
    },
    {
      "genre": "Strategy",
      "sold": 115
    },
    {
      "genre": "Action",
      "sold": 120
    },
    {
      "genre": "Shooter",
      "sold": 350
    },
    {
      "genre": "Other",
      "sold": 150
    }
  ],
  "encode": {
    "x": "genre",
    "y": "sold",
    "color": "genre"
  },
  "interaction": {
    "elementHighlight": true
  }
}
```

## Line with many points

```chart
{"type": "line", "title": "480 points (focus, then wheel zooms)", "height": 256, "data": [{"t": 0.0, "series": "sin", "v": 0.0}, {"t": 0.0, "series": "cos", "v": 11.0}, {"t": 0.1, "series": "sin", "v": 1.098}, {"t": 0.1, "series": "cos", "v": 10.985}, {"t": 0.2, "series": "sin", "v": 2.187}, {"t": 0.2, "series": "cos", "v": 10.941}, {"t": 0.3, "series": "sin", "v": 3.255}, {"t": 0.3, "series": "cos", "v": 10.868}, {"t": 0.4, "series": "sin", "v": 4.294}, {"t": 0.4, "series": "cos", "v": 10.766}, {"t": 0.5, "series": "sin", "v": 5.294}, {"t": 0.5, "series": "cos", "v": 10.636}, {"t": 0.6, "series": "sin", "v": 6.246}, {"t": 0.6, "series": "cos", "v": 10.479}, {"t": 0.7, "series": "sin", "v": 7.142}, {"t": 0.7, "series": "cos", "v": 10.294}, {"t": 0.8, "series": "sin", "v": 7.974}, {"t": 0.8, "series": "cos", "v": 10.084}, {"t": 0.9, "series": "sin", "v": 8.733}, {"t": 0.9, "series": "cos", "v": 9.848}, {"t": 1.0, "series": "sin", "v": 9.415}, {"t": 1.0, "series": "cos", "v": 9.589}, {"t": 1.1, "series": "sin", "v": 10.012}, {"t": 1.1, "series": "cos", "v": 9.307}, {"t": 1.2, "series": "sin", "v": 10.52}, {"t": 1.2, "series": "cos", "v": 9.005}, {"t": 1.3, "series": "sin", "v": 10.936}, {"t": 1.3, "series": "cos", "v": 8.682}, {"t": 1.4, "series": "sin", "v": 11.254}, {"t": 1.4, "series": "cos", "v": 8.342}, {"t": 1.5, "series": "sin", "v": 11.475}, {"t": 1.5, "series": "cos", "v": 7.985}, {"t": 1.6, "series": "sin", "v": 11.596}, {"t": 1.6, "series": "cos", "v": 7.614}, {"t": 1.7, "series": "sin", "v": 11.617}, {"t": 1.7, "series": "cos", "v": 7.23}, {"t": 1.8, "series": "sin", "v": 11.538}, {"t": 1.8, "series": "cos", "v": 6.835}, {"t": 1.9, "series": "sin", "v": 11.363}, {"t": 1.9, "series": "cos", "v": 6.431}, {"t": 2.0, "series": "sin", "v": 11.093}, {"t": 2.0, "series": "cos", "v": 6.02}, {"t": 2.1, "series": "sin", "v": 10.732}, {"t": 2.1, "series": "cos", "v": 5.604}, {"t": 2.2, "series": "sin", "v": 10.285}, {"t": 2.2, "series": "cos", "v": 5.185}, {"t": 2.3, "series": "sin", "v": 9.757}, {"t": 2.3, "series": "cos", "v": 4.765}, {"t": 2.4, "series": "sin", "v": 9.155}, {"t": 2.4, "series": "cos", "v": 4.346}, {"t": 2.5, "series": "sin", "v": 8.485}, {"t": 2.5, "series": "cos", "v": 3.931}, {"t": 2.6, "series": "sin", "v": 7.755}, {"t": 2.6, "series": "cos", "v": 3.52}, {"t": 2.7, "series": "sin", "v": 6.974}, {"t": 2.7, "series": "cos", "v": 3.117}, {"t": 2.8, "series": "sin", "v": 6.15}, {"t": 2.8, "series": "cos", "v": 2.723}, {"t": 2.9, "series": "sin", "v": 5.292}, {"t": 2.9, "series": "cos", "v": 2.341}, {"t": 3.0, "series": "sin", "v": 4.411}, {"t": 3.0, "series": "cos", "v": 1.971}, {"t": 3.1, "series": "sin", "v": 3.516}, {"t": 3.1, "series": "cos", "v": 1.616}, {"t": 3.2, "series": "sin", "v": 2.616}, {"t": 3.2, "series": "cos", "v": 1.278}, {"t": 3.3, "series": "sin", "v": 1.723}, {"t": 3.3, "series": "cos", "v": 0.958}, {"t": 3.4, "series": "sin", "v": 0.845}, {"t": 3.4, "series": "cos", "v": 0.658}, {"t": 3.5, "series": "sin", "v": -0.008}, {"t": 3.5, "series": "cos", "v": 0.379}, {"t": 3.6, "series": "sin", "v": -0.825}, {"t": 3.6, "series": "cos", "v": 0.122}, {"t": 3.7, "series": "sin", "v": -1.598}, {"t": 3.7, "series": "cos", "v": -0.11}, {"t": 3.8, "series": "sin", "v": -2.319}, {"t": 3.8, "series": "cos", "v": -0.318}, {"t": 3.9, "series": "sin", "v": -2.978}, {"t": 3.9, "series": "cos", "v": -0.499}, {"t": 4.0, "series": "sin", "v": -3.568}, {"t": 4.0, "series": "cos", "v": -0.653}, {"t": 4.1, "series": "sin", "v": -4.083}, {"t": 4.1, "series": "cos", "v": -0.78}, {"t": 4.2, "series": "sin", "v": -4.516}, {"t": 4.2, "series": "cos", "v": -0.878}, {"t": 4.3, "series": "sin", "v": -4.862}, {"t": 4.3, "series": "cos", "v": -0.948}, {"t": 4.4, "series": "sin", "v": -5.116}, {"t": 4.4, "series": "cos", "v": -0.989}, {"t": 4.5, "series": "sin", "v": -5.275}, {"t": 4.5, "series": "cos", "v": -1.0}, {"t": 4.6, "series": "sin", "v": -5.337}, {"t": 4.6, "series": "cos", "v": -0.982}, {"t": 4.7, "series": "sin", "v": -5.299}, {"t": 4.7, "series": "cos", "v": -0.934}, {"t": 4.8, "series": "sin", "v": -5.162}, {"t": 4.8, "series": "cos", "v": -0.857}, {"t": 4.9, "series": "sin", "v": -4.925}, {"t": 4.9, "series": "cos", "v": -0.752}, {"t": 5.0, "series": "sin", "v": -4.589}, {"t": 5.0, "series": "cos", "v": -0.619}, {"t": 5.1, "series": "sin", "v": -4.158}, {"t": 5.1, "series": "cos", "v": -0.458}, {"t": 5.2, "series": "sin", "v": -3.635}, {"t": 5.2, "series": "cos", "v": -0.27}, {"t": 5.3, "series": "sin", "v": -3.023}, {"t": 5.3, "series": "cos", "v": -0.057}, {"t": 5.4, "series": "sin", "v": -2.328}, {"t": 5.4, "series": "cos", "v": 0.182}, {"t": 5.5, "series": "sin", "v": -1.555}, {"t": 5.5, "series": "cos", "v": 0.444}, {"t": 5.6, "series": "sin", "v": -0.713}, {"t": 5.6, "series": "cos", "v": 0.728}, {"t": 5.7, "series": "sin", "v": 0.193}, {"t": 5.7, "series": "cos", "v": 1.033}, {"t": 5.8, "series": "sin", "v": 1.154}, {"t": 5.8, "series": "cos", "v": 1.357}, {"t": 5.9, "series": "sin", "v": 2.161}, {"t": 5.9, "series": "cos", "v": 1.7}, {"t": 6.0, "series": "sin", "v": 3.206}, {"t": 6.0, "series": "cos", "v": 2.058}, {"t": 6.1, "series": "sin", "v": 4.278}, {"t": 6.1, "series": "cos", "v": 2.431}, {"t": 6.2, "series": "sin", "v": 5.369}, {"t": 6.2, "series": "cos", "v": 2.817}, {"t": 6.3, "series": "sin", "v": 6.468}, {"t": 6.3, "series": "cos", "v": 3.213}, {"t": 6.4, "series": "sin", "v": 7.565}, {"t": 6.4, "series": "cos", "v": 3.618}, {"t": 6.5, "series": "sin", "v": 8.651}, {"t": 6.5, "series": "cos", "v": 4.03}, {"t": 6.6, "series": "sin", "v": 9.715}, {"t": 6.6, "series": "cos", "v": 4.446}, {"t": 6.7, "series": "sin", "v": 10.748}, {"t": 6.7, "series": "cos", "v": 4.866}, {"t": 6.8, "series": "sin", "v": 11.741}, {"t": 6.8, "series": "cos", "v": 5.286}, {"t": 6.9, "series": "sin", "v": 12.684}, {"t": 6.9, "series": "cos", "v": 5.704}, {"t": 7.0, "series": "sin", "v": 13.57}, {"t": 7.0, "series": "cos", "v": 6.119}, {"t": 7.1, "series": "sin", "v": 14.39}, {"t": 7.1, "series": "cos", "v": 6.529}, {"t": 7.2, "series": "sin", "v": 15.137}, {"t": 7.2, "series": "cos", "v": 6.931}, {"t": 7.3, "series": "sin", "v": 15.804}, {"t": 7.3, "series": "cos", "v": 7.323}, {"t": 7.4, "series": "sin", "v": 16.387}, {"t": 7.4, "series": "cos", "v": 7.705}, {"t": 7.5, "series": "sin", "v": 16.88}, {"t": 7.5, "series": "cos", "v": 8.073}, {"t": 7.6, "series": "sin", "v": 17.279}, {"t": 7.6, "series": "cos", "v": 8.425}, {"t": 7.7, "series": "sin", "v": 17.582}, {"t": 7.7, "series": "cos", "v": 8.762}, {"t": 7.8, "series": "sin", "v": 17.785}, {"t": 7.8, "series": "cos", "v": 9.079}, {"t": 7.9, "series": "sin", "v": 17.889}, {"t": 7.9, "series": "cos", "v": 9.377}, {"t": 8.0, "series": "sin", "v": 17.894}, {"t": 8.0, "series": "cos", "v": 9.653}, {"t": 8.1, "series": "sin", "v": 17.799}, {"t": 8.1, "series": "cos", "v": 9.907}, {"t": 8.2, "series": "sin", "v": 17.607}, {"t": 8.2, "series": "cos", "v": 10.136}, {"t": 8.3, "series": "sin", "v": 17.322}, {"t": 8.3, "series": "cos", "v": 10.341}, {"t": 8.4, "series": "sin", "v": 16.946}, {"t": 8.4, "series": "cos", "v": 10.519}, {"t": 8.5, "series": "sin", "v": 16.485}, {"t": 8.5, "series": "cos", "v": 10.67}, {"t": 8.6, "series": "sin", "v": 15.944}, {"t": 8.6, "series": "cos", "v": 10.793}, {"t": 8.7, "series": "sin", "v": 15.33}, {"t": 8.7, "series": "cos", "v": 10.888}, {"t": 8.8, "series": "sin", "v": 14.649}, {"t": 8.8, "series": "cos", "v": 10.955}, {"t": 8.9, "series": "sin", "v": 13.91}, {"t": 8.9, "series": "cos", "v": 10.992}, {"t": 9.0, "series": "sin", "v": 13.121}, {"t": 9.0, "series": "cos", "v": 10.999}, {"t": 9.1, "series": "sin", "v": 12.291}, {"t": 9.1, "series": "cos", "v": 10.977}, {"t": 9.2, "series": "sin", "v": 11.429}, {"t": 9.2, "series": "cos", "v": 10.926}, {"t": 9.3, "series": "sin", "v": 10.545}, {"t": 9.3, "series": "cos", "v": 10.846}, {"t": 9.4, "series": "sin", "v": 9.648}, {"t": 9.4, "series": "cos", "v": 10.738}, {"t": 9.5, "series": "sin", "v": 8.748}, {"t": 9.5, "series": "cos", "v": 10.601}, {"t": 9.6, "series": "sin", "v": 7.857}, {"t": 9.6, "series": "cos", "v": 10.437}, {"t": 9.7, "series": "sin", "v": 6.982}, {"t": 9.7, "series": "cos", "v": 10.246}, {"t": 9.8, "series": "sin", "v": 6.135}, {"t": 9.8, "series": "cos", "v": 10.029}, {"t": 9.9, "series": "sin", "v": 5.325}, {"t": 9.9, "series": "cos", "v": 9.788}, {"t": 10.0, "series": "sin", "v": 4.56}, {"t": 10.0, "series": "cos", "v": 9.523}, {"t": 10.1, "series": "sin", "v": 3.849}, {"t": 10.1, "series": "cos", "v": 9.237}, {"t": 10.2, "series": "sin", "v": 3.201}, {"t": 10.2, "series": "cos", "v": 8.929}, {"t": 10.3, "series": "sin", "v": 2.623}, {"t": 10.3, "series": "cos", "v": 8.602}, {"t": 10.4, "series": "sin", "v": 2.122}, {"t": 10.4, "series": "cos", "v": 8.258}, {"t": 10.5, "series": "sin", "v": 1.703}, {"t": 10.5, "series": "cos", "v": 7.897}, {"t": 10.6, "series": "sin", "v": 1.372}, {"t": 10.6, "series": "cos", "v": 7.523}, {"t": 10.7, "series": "sin", "v": 1.134}, {"t": 10.7, "series": "cos", "v": 7.136}, {"t": 10.8, "series": "sin", "v": 0.991}, {"t": 10.8, "series": "cos", "v": 6.739}, {"t": 10.9, "series": "sin", "v": 0.946}, {"t": 10.9, "series": "cos", "v": 6.333}, {"t": 11.0, "series": "sin", "v": 1.0}, {"t": 11.0, "series": "cos", "v": 5.92}, {"t": 11.1, "series": "sin", "v": 1.154}, {"t": 11.1, "series": "cos", "v": 5.503}, {"t": 11.2, "series": "sin", "v": 1.408}, {"t": 11.2, "series": "cos", "v": 5.084}, {"t": 11.3, "series": "sin", "v": 1.76}, {"t": 11.3, "series": "cos", "v": 4.664}, {"t": 11.4, "series": "sin", "v": 2.207}, {"t": 11.4, "series": "cos", "v": 4.246}, {"t": 11.5, "series": "sin", "v": 2.745}, {"t": 11.5, "series": "cos", "v": 3.831}, {"t": 11.6, "series": "sin", "v": 3.372}, {"t": 11.6, "series": "cos", "v": 3.423}, {"t": 11.7, "series": "sin", "v": 4.08}, {"t": 11.7, "series": "cos", "v": 3.022}, {"t": 11.8, "series": "sin", "v": 4.865}, {"t": 11.8, "series": "cos", "v": 2.63}, {"t": 11.9, "series": "sin", "v": 5.719}, {"t": 11.9, "series": "cos", "v": 2.251}, {"t": 12.0, "series": "sin", "v": 6.634}, {"t": 12.0, "series": "cos", "v": 1.884}, {"t": 12.1, "series": "sin", "v": 7.604}, {"t": 12.1, "series": "cos", "v": 1.533}, {"t": 12.2, "series": "sin", "v": 8.618}, {"t": 12.2, "series": "cos", "v": 1.199}, {"t": 12.3, "series": "sin", "v": 9.668}, {"t": 12.3, "series": "cos", "v": 0.884}, {"t": 12.4, "series": "sin", "v": 10.744}, {"t": 12.4, "series": "cos", "v": 0.589}, {"t": 12.5, "series": "sin", "v": 11.837}, {"t": 12.5, "series": "cos", "v": 0.315}, {"t": 12.6, "series": "sin", "v": 12.936}, {"t": 12.6, "series": "cos", "v": 0.064}, {"t": 12.7, "series": "sin", "v": 14.032}, {"t": 12.7, "series": "cos", "v": -0.162}, {"t": 12.8, "series": "sin", "v": 15.115}, {"t": 12.8, "series": "cos", "v": -0.364}, {"t": 12.9, "series": "sin", "v": 16.175}, {"t": 12.9, "series": "cos", "v": -0.538}, {"t": 13.0, "series": "sin", "v": 17.202}, {"t": 13.0, "series": "cos", "v": -0.686}, {"t": 13.1, "series": "sin", "v": 18.187}, {"t": 13.1, "series": "cos", "v": -0.806}, {"t": 13.2, "series": "sin", "v": 19.121}, {"t": 13.2, "series": "cos", "v": -0.898}, {"t": 13.3, "series": "sin", "v": 19.996}, {"t": 13.3, "series": "cos", "v": -0.961}, {"t": 13.4, "series": "sin", "v": 20.804}, {"t": 13.4, "series": "cos", "v": -0.994}, {"t": 13.5, "series": "sin", "v": 21.538}, {"t": 13.5, "series": "cos", "v": -0.998}, {"t": 13.6, "series": "sin", "v": 22.192}, {"t": 13.6, "series": "cos", "v": -0.973}, {"t": 13.7, "series": "sin", "v": 22.76}, {"t": 13.7, "series": "cos", "v": -0.918}, {"t": 13.8, "series": "sin", "v": 23.237}, {"t": 13.8, "series": "cos", "v": -0.835}, {"t": 13.9, "series": "sin", "v": 23.62}, {"t": 13.9, "series": "cos", "v": -0.723}, {"t": 14.0, "series": "sin", "v": 23.906}, {"t": 14.0, "series": "cos", "v": -0.583}, {"t": 14.1, "series": "sin", "v": 24.093}, {"t": 14.1, "series": "cos", "v": -0.415}, {"t": 14.2, "series": "sin", "v": 24.18}, {"t": 14.2, "series": "cos", "v": -0.221}, {"t": 14.3, "series": "sin", "v": 24.168}, {"t": 14.3, "series": "cos", "v": -0.002}, {"t": 14.4, "series": "sin", "v": 24.057}, {"t": 14.4, "series": "cos", "v": 0.243}, {"t": 14.5, "series": "sin", "v": 23.849}, {"t": 14.5, "series": "cos", "v": 0.51}, {"t": 14.6, "series": "sin", "v": 23.548}, {"t": 14.6, "series": "cos", "v": 0.799}, {"t": 14.7, "series": "sin", "v": 23.157}, {"t": 14.7, "series": "cos", "v": 1.109}, {"t": 14.8, "series": "sin", "v": 22.683}, {"t": 14.8, "series": "cos", "v": 1.438}, {"t": 14.9, "series": "sin", "v": 22.129}, {"t": 14.9, "series": "cos", "v": 1.785}, {"t": 15.0, "series": "sin", "v": 21.503}, {"t": 15.0, "series": "cos", "v": 2.147}, {"t": 15.1, "series": "sin", "v": 20.812}, {"t": 15.1, "series": "cos", "v": 2.523}, {"t": 15.2, "series": "sin", "v": 20.064}, {"t": 15.2, "series": "cos", "v": 2.911}, {"t": 15.3, "series": "sin", "v": 19.267}, {"t": 15.3, "series": "cos", "v": 3.31}, {"t": 15.4, "series": "sin", "v": 18.431}, {"t": 15.4, "series": "cos", "v": 3.717}, {"t": 15.5, "series": "sin", "v": 17.565}, {"t": 15.5, "series": "cos", "v": 4.13}, {"t": 15.6, "series": "sin", "v": 16.678}, {"t": 15.6, "series": "cos", "v": 4.547}, {"t": 15.7, "series": "sin", "v": 15.78}, {"t": 15.7, "series": "cos", "v": 4.967}, {"t": 15.8, "series": "sin", "v": 14.881}, {"t": 15.8, "series": "cos", "v": 5.386}, {"t": 15.9, "series": "sin", "v": 13.991}, {"t": 15.9, "series": "cos", "v": 5.804}, {"t": 16.0, "series": "sin", "v": 13.121}, {"t": 16.0, "series": "cos", "v": 6.218}, {"t": 16.1, "series": "sin", "v": 12.279}, {"t": 16.1, "series": "cos", "v": 6.626}, {"t": 16.2, "series": "sin", "v": 11.476}, {"t": 16.2, "series": "cos", "v": 7.026}, {"t": 16.3, "series": "sin", "v": 10.719}, {"t": 16.3, "series": "cos", "v": 7.416}, {"t": 16.4, "series": "sin", "v": 10.019}, {"t": 16.4, "series": "cos", "v": 7.794}, {"t": 16.5, "series": "sin", "v": 9.382}, {"t": 16.5, "series": "cos", "v": 8.159}, {"t": 16.6, "series": "sin", "v": 8.816}, {"t": 16.6, "series": "cos", "v": 8.508}, {"t": 16.7, "series": "sin", "v": 8.329}, {"t": 16.7, "series": "cos", "v": 8.84}, {"t": 16.8, "series": "sin", "v": 7.924}, {"t": 16.8, "series": "cos", "v": 9.153}, {"t": 16.9, "series": "sin", "v": 7.609}, {"t": 16.9, "series": "cos", "v": 9.445}, {"t": 17.0, "series": "sin", "v": 7.386}, {"t": 17.0, "series": "cos", "v": 9.716}, {"t": 17.1, "series": "sin", "v": 7.259}, {"t": 17.1, "series": "cos", "v": 9.964}, {"t": 17.2, "series": "sin", "v": 7.231}, {"t": 17.2, "series": "cos", "v": 10.188}, {"t": 17.3, "series": "sin", "v": 7.302}, {"t": 17.3, "series": "cos", "v": 10.386}, {"t": 17.4, "series": "sin", "v": 7.473}, {"t": 17.4, "series": "cos", "v": 10.558}, {"t": 17.5, "series": "sin", "v": 7.744}, {"t": 17.5, "series": "cos", "v": 10.702}, {"t": 17.6, "series": "sin", "v": 8.112}, {"t": 17.6, "series": "cos", "v": 10.819}, {"t": 17.7, "series": "sin", "v": 8.574}, {"t": 17.7, "series": "cos", "v": 10.907}, {"t": 17.8, "series": "sin", "v": 9.128}, {"t": 17.8, "series": "cos", "v": 10.966}, {"t": 17.9, "series": "sin", "v": 9.768}, {"t": 17.9, "series": "cos", "v": 10.996}, {"t": 18.0, "series": "sin", "v": 10.49}, {"t": 18.0, "series": "cos", "v": 10.997}, {"t": 18.1, "series": "sin", "v": 11.287}, {"t": 18.1, "series": "cos", "v": 10.968}, {"t": 18.2, "series": "sin", "v": 12.152}, {"t": 18.2, "series": "cos", "v": 10.91}, {"t": 18.3, "series": "sin", "v": 13.077}, {"t": 18.3, "series": "cos", "v": 10.823}, {"t": 18.4, "series": "sin", "v": 14.054}, {"t": 18.4, "series": "cos", "v": 10.707}, {"t": 18.5, "series": "sin", "v": 15.075}, {"t": 18.5, "series": "cos", "v": 10.564}, {"t": 18.6, "series": "sin", "v": 16.13}, {"t": 18.6, "series": "cos", "v": 10.393}, {"t": 18.7, "series": "sin", "v": 17.21}, {"t": 18.7, "series": "cos", "v": 10.196}, {"t": 18.8, "series": "sin", "v": 18.305}, {"t": 18.8, "series": "cos", "v": 9.973}, {"t": 18.9, "series": "sin", "v": 19.404}, {"t": 18.9, "series": "cos", "v": 9.727}, {"t": 19.0, "series": "sin", "v": 20.499}, {"t": 19.0, "series": "cos", "v": 9.456}, {"t": 19.1, "series": "sin", "v": 21.578}, {"t": 19.1, "series": "cos", "v": 9.165}, {"t": 19.2, "series": "sin", "v": 22.633}, {"t": 19.2, "series": "cos", "v": 8.852}, {"t": 19.3, "series": "sin", "v": 23.654}, {"t": 19.3, "series": "cos", "v": 8.521}, {"t": 19.4, "series": "sin", "v": 24.631}, {"t": 19.4, "series": "cos", "v": 8.173}, {"t": 19.5, "series": "sin", "v": 25.555}, {"t": 19.5, "series": "cos", "v": 7.809}, {"t": 19.6, "series": "sin", "v": 26.42}, {"t": 19.6, "series": "cos", "v": 7.431}, {"t": 19.7, "series": "sin", "v": 27.216}, {"t": 19.7, "series": "cos", "v": 7.041}, {"t": 19.8, "series": "sin", "v": 27.937}, {"t": 19.8, "series": "cos", "v": 6.642}, {"t": 19.9, "series": "sin", "v": 28.576}, {"t": 19.9, "series": "cos", "v": 6.234}, {"t": 20.0, "series": "sin", "v": 29.129}, {"t": 20.0, "series": "cos", "v": 5.82}, {"t": 20.1, "series": "sin", "v": 29.591}, {"t": 20.1, "series": "cos", "v": 5.403}, {"t": 20.2, "series": "sin", "v": 29.958}, {"t": 20.2, "series": "cos", "v": 4.983}, {"t": 20.3, "series": "sin", "v": 30.228}, {"t": 20.3, "series": "cos", "v": 4.563}, {"t": 20.4, "series": "sin", "v": 30.398}, {"t": 20.4, "series": "cos", "v": 4.146}, {"t": 20.5, "series": "sin", "v": 30.468}, {"t": 20.5, "series": "cos", "v": 3.733}, {"t": 20.6, "series": "sin", "v": 30.439}, {"t": 20.6, "series": "cos", "v": 3.326}, {"t": 20.7, "series": "sin", "v": 30.312}, {"t": 20.7, "series": "cos", "v": 2.927}, {"t": 20.8, "series": "sin", "v": 30.088}, {"t": 20.8, "series": "cos", "v": 2.538}, {"t": 20.9, "series": "sin", "v": 29.772}, {"t": 20.9, "series": "cos", "v": 2.161}, {"t": 21.0, "series": "sin", "v": 29.367}, {"t": 21.0, "series": "cos", "v": 1.798}, {"t": 21.1, "series": "sin", "v": 28.878}, {"t": 21.1, "series": "cos", "v": 1.451}, {"t": 21.2, "series": "sin", "v": 28.312}, {"t": 21.2, "series": "cos", "v": 1.122}, {"t": 21.3, "series": "sin", "v": 27.674}, {"t": 21.3, "series": "cos", "v": 0.811}, {"t": 21.4, "series": "sin", "v": 26.973}, {"t": 21.4, "series": "cos", "v": 0.521}, {"t": 21.5, "series": "sin", "v": 26.216}, {"t": 21.5, "series": "cos", "v": 0.253}, {"t": 21.6, "series": "sin", "v": 25.413}, {"t": 21.6, "series": "cos", "v": 0.008}, {"t": 21.7, "series": "sin", "v": 24.571}, {"t": 21.7, "series": "cos", "v": -0.213}, {"t": 21.8, "series": "sin", "v": 23.7}, {"t": 21.8, "series": "cos", "v": -0.408}, {"t": 21.9, "series": "sin", "v": 22.81}, {"t": 21.9, "series": "cos", "v": -0.577}, {"t": 22.0, "series": "sin", "v": 21.911}, {"t": 22.0, "series": "cos", "v": -0.718}, {"t": 22.1, "series": "sin", "v": 21.014}, {"t": 22.1, "series": "cos", "v": -0.831}, {"t": 22.2, "series": "sin", "v": 20.127}, {"t": 22.2, "series": "cos", "v": -0.916}, {"t": 22.3, "series": "sin", "v": 19.26}, {"t": 22.3, "series": "cos", "v": -0.971}, {"t": 22.4, "series": "sin", "v": 18.424}, {"t": 22.4, "series": "cos", "v": -0.998}, {"t": 22.5, "series": "sin", "v": 17.628}, {"t": 22.5, "series": "cos", "v": -0.995}, {"t": 22.6, "series": "sin", "v": 16.881}, {"t": 22.6, "series": "cos", "v": -0.962}, {"t": 22.7, "series": "sin", "v": 16.19}, {"t": 22.7, "series": "cos", "v": -0.901}, {"t": 22.8, "series": "sin", "v": 15.565}, {"t": 22.8, "series": "cos", "v": -0.81}, {"t": 22.9, "series": "sin", "v": 15.012}, {"t": 22.9, "series": "cos", "v": -0.692}, {"t": 23.0, "series": "sin", "v": 14.538}, {"t": 23.0, "series": "cos", "v": -0.545}, {"t": 23.1, "series": "sin", "v": 14.148}, {"t": 23.1, "series": "cos", "v": -0.371}, {"t": 23.2, "series": "sin", "v": 13.848}, {"t": 23.2, "series": "cos", "v": -0.171}, {"t": 23.3, "series": "sin", "v": 13.641}, {"t": 23.3, "series": "cos", "v": 0.055}, {"t": 23.4, "series": "sin", "v": 13.531}, {"t": 23.4, "series": "cos", "v": 0.305}, {"t": 23.5, "series": "sin", "v": 13.519}, {"t": 23.5, "series": "cos", "v": 0.577}, {"t": 23.6, "series": "sin", "v": 13.607}, {"t": 23.6, "series": "cos", "v": 0.872}, {"t": 23.7, "series": "sin", "v": 13.795}, {"t": 23.7, "series": "cos", "v": 1.187}, {"t": 23.8, "series": "sin", "v": 14.082}, {"t": 23.8, "series": "cos", "v": 1.52}, {"t": 23.9, "series": "sin", "v": 14.466}, {"t": 23.9, "series": "cos", "v": 1.87}], "encode": {"x": "t", "y": "v", "color": "series"}, "interaction": {"sliderWheel": true}}
```

## Pie

```chart
{
  "type": "interval",
  "title": "Share",
  "height": 256,
  "data": [
    {
      "item": "Rust",
      "count": 40
    },
    {
      "item": "Go",
      "count": 21
    },
    {
      "item": "TypeScript",
      "count": 17
    },
    {
      "item": "Python",
      "count": 13
    },
    {
      "item": "Other",
      "count": 9
    }
  ],
  "transform": [
    {
      "type": "stackY"
    }
  ],
  "coordinate": {
    "type": "theta",
    "outerRadius": 0.8
  },
  "encode": {
    "y": "count",
    "color": "item"
  },
  "legend": {
    "color": {
      "position": "right"
    }
  }
}
```

## Animated

```chart
{
  "type": "interval",
  "title": "Animated enter (2s growInY)",
  "height": 192,
  "data": [
    {
      "month": "Jan",
      "value": 3
    },
    {
      "month": "Feb",
      "value": 7
    },
    {
      "month": "Mar",
      "value": 4
    },
    {
      "month": "Apr",
      "value": 9
    },
    {
      "month": "May",
      "value": 6
    },
    {
      "month": "Jun",
      "value": 11
    }
  ],
  "encode": {
    "x": "month",
    "y": "value"
  },
  "animate": {
    "enter": {
      "type": "growInY",
      "duration": 2000
    }
  }
}
```

## Diagram (Mermaid)

A `mermaid` block (flowchart or sequence diagram) renders as a figure too, with the same rules: no
chrome, an inline error box only when it fails to parse. See
[`chart-authoring.md`](chart-authoring.md#diagrams-mermaid).

```mermaid
flowchart LR
  req([Request]) --> auth{Signed in?}
  auth -->|yes| api[API] --> db[(DB)]
  auth -->|no| deny[/401/]
```

## Spec error

```chart
{"type": "interval", "encode": {"x": "a", "y": "b"},
```

Plain code blocks are untouched:

```json
{"type": "interval"}
```
