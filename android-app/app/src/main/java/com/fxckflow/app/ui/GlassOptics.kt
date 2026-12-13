package com.fxckflow.app.ui

import android.graphics.Paint
import android.graphics.RuntimeShader
import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas

/** Original bounded refraction. Samples an authored color field, never another app or text. */
private const val LENS = """
uniform float2 dims;
uniform float radius;
uniform float profile;
float lensDistance(float2 p, float2 extent, float r) {
    float2 q = abs(p) - extent + r;
    return length(max(q, float2(0.0))) + min(max(q.x, q.y), 0.0) - r;
}
float3 colorField(float2 p) {
    float band = p.y + 0.30 * sin(p.x * 2.9 + 0.5);
    float teal = exp(-5.0 * length(p - float2(-0.27, -0.16)));
    float lilac = exp(-4.1 * length(p - float2(0.43, 0.24)));
    float reflection = exp(-14.0 * abs(band + 0.17));
    return float3(.045, .078, .145) + teal * float3(.12,.36,.31)
        + lilac * float3(.19,.19,.41) + reflection * float3(.095,.165,.18);
}
half4 main(float2 xy) {
    float2 p = xy - dims * 0.5;
    float h = max(1.0, dims.y);
    float d = lensDistance(p, dims * 0.5 - 1.5, radius);
    float alpha = 1.0 - smoothstep(-0.8, 0.8, d);
    float inside = max(0.0, -d) / h;
    float bend = exp(-inside * 16.0);
    float2 uv = p / dims + normalize(p + float2(.02)) * bend * mix(.14,.28,profile);
    float3 field = colorField(uv);
    float spec = clamp(.50 - p.y / h - .30 * p.x / dims.x, .16, 1.0);
    float rim = exp(-abs(d + 1.4) / max(1.35,h*.014));
    float tint = exp(-abs(d + 4.0) / max(2.0,h*.027));
    float3 outColor = field + spec * .35 * rim * float3(.88,1.0,1.0)
       + tint * bend * float3(.034,.061,.108);
    return half4(half3(outColor * alpha), half(alpha));
}
"""

@Composable
internal fun rememberLiquidShader(): RuntimeShader? = remember {
    if (android.os.Build.VERSION.SDK_INT < 33) null
    else runCatching { RuntimeShader(LENS) }
        .onFailure { android.util.Log.w("FxckFlowGlass", "Lens setup rejected; using static glass", it) }
        .getOrNull()
}

@Composable
internal fun LiquidLens(modifier: Modifier, shader: RuntimeShader?, orb: Boolean = false) {
    val paint = remember(shader) { Paint(Paint.ANTI_ALIAS_FLAG).apply { this.shader = shader } }
    val fallback = remember {
        Brush.linearGradient(listOf(Color(0xFF487B87), Color(0xFF24364D), Color(0xFF343457)))
    }
    val logged = remember { booleanArrayOf(false) }
    Canvas(modifier) {
        val r = size.height * 0.5f
        var drawn = false
        if (shader != null && size.width > 0 && size.height > 0) {
            drawn = runCatching {
                drawIntoCanvas {
                    val canvas = it.nativeCanvas
                    check(canvas.isHardwareAccelerated)
                    shader.setFloatUniform("dims", size.width, size.height)
                    shader.setFloatUniform("radius", r)
                    shader.setFloatUniform("profile", if (orb) 1f else 0f)
                    canvas.drawRect(0f, 0f, size.width, size.height, paint)
                }
                true
            }.getOrDefault(false)
        }
        if (!logged[0]) {
            logged[0] = true
            android.util.Log.i("FxckFlowGlass", (if (orb) "orb" else "dock") + (if (drawn) ": shader" else ": static"))
        }
        if (!drawn) drawRoundRect(fallback, cornerRadius = CornerRadius(r))
    }
}

@Composable
internal fun GlassSelection(position: androidx.compose.runtime.State<Float>, modifier: Modifier) {
    Canvas(modifier) {
        val width = size.width / 4f
        val left = width * position.value + 2f
        val rect = Size((width - 4f).coerceAtLeast(0f), (size.height - 4f).coerceAtLeast(0f))
        val corner = CornerRadius(size.height * .36f)
        drawRoundRect(
            Brush.verticalGradient(listOf(Color(0x858EDFCC), Color(0x533D95AD), Color(0x31275C79))),
            topLeft = Offset(left, 2f), size = rect, cornerRadius = corner,
        )
        drawRoundRect(
            Brush.verticalGradient(listOf(Color(0xB097E5DD), Color(0x194ACEFB), Color(0x5165AAE7))),
            topLeft = Offset(left + .75f, 2.75f),
            size = Size((rect.width - 1.5f).coerceAtLeast(0f), (rect.height - 1.5f).coerceAtLeast(0f)),
            cornerRadius = corner, style = androidx.compose.ui.graphics.drawscope.Stroke(1.5f),
        )
    }
}

