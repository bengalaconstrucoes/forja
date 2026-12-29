//! Animação de montagem por translação das peças declaradas nas etapas.
use crate::geom::{self,Tri};
use std::collections::HashSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command,Stdio};

fn tempo(ms:u64)->String {format!("{:02}:{:02}:{:02},{:03}",ms/3600000,(ms/60000)%60,(ms/1000)%60,ms%1000)}
fn wav_duracao(p:&Path)->Option<f64> {
    let b=std::fs::read(p).ok()?;
    if b.len()<44||&b[..4]!=b"RIFF"||&b[8..12]!=b"WAVE" {return None;}
    let rate=u32::from_le_bytes(b[28..32].try_into().ok()?) as f64;
    let mut i=12;
    while i+8<=b.len() {let len=u32::from_le_bytes(b[i+4..i+8].try_into().ok()?) as usize;
        if &b[i..i+4]==b"data" {return (rate>0.0).then_some(len as f64/rate);}
        i=i.checked_add(8+len+(len%2))?;
    } None
}
fn falar(dir:&Path,texto:&str,n:usize)->Result<(String,f64),String> {
    let txt=dir.join(format!("fala{n}.txt")); let wav=dir.join(format!("fala{n}.wav"));
    std::fs::write(&txt,texto).map_err(|e|e.to_string())?;
    #[cfg(windows)]
    let mut cmd={let mut c=Command::new("powershell");c.args(["-NoProfile","-NonInteractive","-Command", "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.Speech; $s=New-Object System.Speech.Synthesis.SpeechSynthesizer; $v=$s.GetInstalledVoices() | Where-Object { $_.Enabled -and $_.VoiceInfo.Culture.Name -like 'pt*' } | Select-Object -First 1; if (!$v) { throw 'Voz portuguesa indisponível' }; $s.SelectVoice($v.VoiceInfo.Name); $s.SetOutputToWaveFile($env:FORJA_WAV); $s.Speak([IO.File]::ReadAllText($env:FORJA_TEXTO)); $s.Dispose()"]);c};
    #[cfg(not(windows))]
    let mut cmd={let mut c=Command::new("espeak");c.args(["-v","pt-br","-w"]).arg(&wav).arg("-f").arg(&txt);c};
    let r=cmd.env("FORJA_WAV",&wav).env("FORJA_TEXTO",&txt).output().map_err(|e|format!("Narrador indisponível: {e}"))?;
    if !r.status.success(){return Err("Não foi possível gerar a voz portuguesa.".into());}
    let dur=wav_duracao(&wav).ok_or("Áudio WAV inválido.")?;
    Ok((format!("fala{n}.wav"),dur))
}

pub fn gerar(cena:&crate::scene::Scene,dir:&Path,narracao:bool)->Result<(),String> {
    let projeto=cena.projeto.as_ref().ok_or("Projeto ausente.")?;
    let etapas:Vec<_>=projeto.etapas.iter().filter(|e|!e.partes.is_empty()).collect();
    if etapas.is_empty(){return Err("Vincule partes às etapas para animar a montagem.".into());}
    if etapas.len()>30{return Err("Máximo de 30 etapas animadas.".into());}
    let res=crate::scene::avaliar(cena)?;
    let mut pecas=Vec::<(String,Vec<Tri>)>::new();
    for s in &res.solids {if s.visible {pecas.push((s.name.clone(),geom::triangulos(std::slice::from_ref(s))));}}
    let mut vistos=HashSet::new();
    for e in &etapas {for nome in &e.partes {
        if !pecas.iter().any(|(n,t)|n==nome&&!t.is_empty()){return Err(format!("Peça ausente: {nome}"));}
        if !vistos.insert(nome.clone()){return Err(format!("Peça repetida em etapas: {nome}"));}
    }}
    let todas:Vec<Tri>=pecas.iter().flat_map(|(_,t)|t.iter().copied()).collect();
    let m=geom::metricas(&todas).ok_or("Cena vazia.")?;
    let altura=(0..3).map(|i|m.max[i]-m.min[i]).fold(0.0,f64::max).max(1.0)*0.25;
    // A referência inclui extremos de movimento para manter a câmera fixa.
    let mut refcam=todas.clone();
    for mut t in todas.iter().copied() {for p in &mut t.p {p[2]+=altura;} refcam.push(t);}
    let tmp=dir.join("animacao_tmp");std::fs::create_dir(&tmp).map_err(|e|e.to_string())?;
    let result=(|| {
        let abs=std::fs::canonicalize(&tmp).map_err(|e|e.to_string())?;
        let mut audios=Vec::new();let mut legendas=String::new();let mut quadro=0u64;let mut pronto=HashSet::new();
        let mut child=Command::new("ffmpeg").current_dir(&abs).args(["-hide_banner","-loglevel","error","-nostdin","-y","-f","rawvideo","-pixel_format","rgb24","-video_size","640x480","-framerate","12","-i","pipe:0","-c:v","libx264","-pix_fmt","yuv420p","-preset","fast","base.mp4"])
            .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|format!("FFmpeg indisponível: {e}"))?;
        let mut entrada=child.stdin.take().ok_or("Entrada de vídeo indisponível.")?;
        let frames=(|| {
            for (i,e) in etapas.iter().enumerate() {
                let fala=format!("{}. {}. {}",i+1,e.titulo,e.instrucao);
                let dur=if narracao {let (nome,d)=falar(&abs,&fala,i)?;audios.push(nome);d+1.0} else {3.0};
                let total=(dur*12.0).ceil().max(24.0) as u64;
                if narracao {if let Some(ultimo)=audios.last_mut() {let nome:String=std::mem::take(ultimo);*ultimo=format!("file '{nome}'\nduration {:.6}\n",total as f64/12.0);}}
                if total>3600 {return Err("Etapa longa demais para animação.".into());}
                let inicio=quadro*1000/12;
                for f in 0..total {
                    let t=(f as f64/(total as f64*0.75)).min(1.0);let ease=t*t*(3.0-2.0*t);
                    let mut tris=Vec::new();
                    for (nome,ts) in &pecas {
                        let atual=e.partes.contains(nome);
                        if !atual&&!pronto.contains(nome) {continue;}
                        for mut tri in ts.iter().copied() {
                            if atual {for p in &mut tri.p {p[2]+=altura*(1.0-ease);}}
                            tris.push(tri);
                        }
                    }
                    let rgb=crate::render::renderizar_enquadrado(&tris,&refcam,640,480)?;
                    entrada.write_all(&rgb).map_err(|e|format!("Falha ao codificar: {e}"))?;
                    quadro+=1;
                }
                legendas.push_str(&format!("{}\n{} --> {}\n{}\n\n",i+1,tempo(inicio),tempo(quadro*1000/12),fala.replace(['\r','\n']," ")));
                pronto.extend(e.partes.iter().cloned());
            }
            Ok::<(),String>(())
        })();
        drop(entrada);
        let status=child.wait().map_err(|e|e.to_string())?;
        frames?; if !status.success(){return Err("FFmpeg não codificou a animação.".into());}
        std::fs::write(abs.join("legendas.srt"),&legendas).map_err(|e|e.to_string())?;
        if narracao {
            // Cada voz é seguida de silêncio até o início da etapa seguinte.
            let mut lista=String::new();
            for n in &audios {lista.push_str(n);}
            std::fs::write(abs.join("audio.txt"),lista).map_err(|e|e.to_string())?;
        }
        let mut cmd=Command::new("ffmpeg");cmd.current_dir(&abs).args(["-hide_banner","-loglevel","error","-nostdin","-y","-i","base.mp4"]);
        if narracao {cmd.args(["-f","concat","-safe","0","-i","audio.txt"]);}
        cmd.args(["-i","legendas.srt","-map","0:v"]);
        if narracao {cmd.args(["-map","1:a","-c:a","aac","-af","aresample=async=1:first_pts=0,apad","-shortest","-map","2:s"]);} else {cmd.args(["-map","1:s"]);}
        cmd.args(["-c:v","copy","-c:s","mov_text","-movflags","+faststart","final.mp4"]);
        let out=cmd.output().map_err(|e|e.to_string())?;
        if !out.status.success(){return Err(format!("Falha ao finalizar vídeo: {}",String::from_utf8_lossy(&out.stderr)));}
        std::fs::copy(abs.join("final.mp4"),dir.join("montagem_3d.mp4")).map_err(|e|e.to_string())?;
        std::fs::write(dir.join("montagem_3d.srt"),legendas).map_err(|e|e.to_string())?;
        Ok(())
    })();
    let _=std::fs::remove_dir_all(tmp);result
}
