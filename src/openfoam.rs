//! Gera caso inicial para simpleFoam e snappyHexMesh (OpenCFD).
use crate::engenharia::OpenFoam;
use std::path::Path;
fn vec(v:[f64;3])->String {format!("({:.9} {:.9} {:.9})",v[0]/1000.0,v[1]/1000.0,v[2]/1000.0)}
fn cab(nome:&str)->String {format!("FoamFile\n{{ version 2.0; format ascii; class dictionary; object {nome}; }}\n")}
pub fn gerar(c:&OpenFoam,res:&crate::scene::SceneResult,dir:&Path)->Result<(),String> {
    if !c.velocidade_m_s.is_finite()||c.velocidade_m_s<=0.0||!c.viscosidade_cinematica_m2_s.is_finite()||c.viscosidade_cinematica_m2_s<=0.0
        ||c.celulas.iter().any(|n|*n<4||*n>500)|| (0..3).any(|i|!c.dominio_min_mm[i].is_finite()||!c.dominio_max_mm[i].is_finite()||c.dominio_min_mm[i]>=c.dominio_max_mm[i]) {
        return Err("Domínio, células ou propriedades inválidos.".into());
    }
    let s=res.solids.iter().find(|s|s.visible&&s.name==c.parte).ok_or("Parte não encontrada.")?;
    let tris=crate::geom::triangulos(std::slice::from_ref(s));
    let m=crate::geom::metricas(&tris).ok_or("Geometria vazia.")?;
    if (0..3).any(|i|m.min[i]<=c.dominio_min_mm[i]||m.max[i]>=c.dominio_max_mm[i]) {return Err("A superfície deve ficar dentro do domínio com margem.".into());}
    let dx=(c.dominio_max_mm[0]-c.dominio_min_mm[0])/c.celulas[0] as f64;
    if m.min[0]<=c.dominio_min_mm[0]+dx {return Err("Reserve uma célula livre na entrada para locationInMesh.".into());}
    std::fs::create_dir(dir).map_err(|e|format!("Pasta OpenFOAM deve ser nova: {e}"))?;
    for p in ["system","constant/triSurface","0"] {std::fs::create_dir_all(dir.join(p)).map_err(|e|e.to_string())?;}
    let gravar=|p:&str,t:String|std::fs::write(dir.join(p),t).map_err(|e|e.to_string());
    let mut stl="solid objeto\n".to_string();
    for t in &tris {
        let n=crate::geom::normalize(crate::geom::cross(crate::geom::sub(t.p[1],t.p[0]),crate::geom::sub(t.p[2],t.p[0])));
        stl.push_str(&format!(" facet normal {} {} {}\n  outer loop\n",n[0],n[1],n[2]));
        for p in t.p {stl.push_str(&format!("   vertex {:.9} {:.9} {:.9}\n",p[0]/1000.0,p[1]/1000.0,p[2]/1000.0));}
        stl.push_str("  endloop\n endfacet\n");
    } stl.push_str("endsolid objeto\n");gravar("constant/triSurface/objeto.stl",stl)?;
    let [a,b,d]=c.dominio_min_mm;let [x,y,z]=c.dominio_max_mm;
    let vertices=[[a,b,d],[x,b,d],[x,y,d],[a,y,d],[a,b,z],[x,b,z],[x,y,z],[a,y,z]].map(vec);
    gravar("system/blockMeshDict",format!("{} convertToMeters 1; vertices ({}); blocks (hex (0 1 2 3 4 5 6 7) ({} {} {}) simpleGrading (1 1 1)); edges (); boundary (entrada {{type patch; faces ((0 4 7 3));}} saida {{type patch; faces ((1 2 6 5));}} lados {{type patch; faces ((0 1 5 4)(3 7 6 2)(0 3 2 1)(4 5 6 7));}}); mergePatchPairs ();\n",cab("blockMeshDict"),vertices.join(" "),c.celulas[0],c.celulas[1],c.celulas[2]))?;
    let loc=vec([a+dx*0.5,b+(y-b)*0.5,d+(z-d)*0.5]);
    gravar("system/snappyHexMeshDict",format!(r#"{}
castellatedMesh true; snap true; addLayers false;
geometry {{ objeto.stl {{ type triSurfaceMesh; name objeto; }} }}
castellatedMeshControls {{ maxLocalCells 1000000; maxGlobalCells 2000000; minRefinementCells 0;
maxLoadUnbalance 0.1; nCellsBetweenLevels 3; features ();
refinementSurfaces {{ objeto {{ level (1 2); patchInfo {{ type wall; }} }} }}
resolveFeatureAngle 30; refinementRegions {{}} locationInMesh {loc}; allowFreeStandingZoneFaces true; }}
snapControls {{ nSmoothPatch 3; tolerance 2.0; nSolveIter 30; nRelaxIter 5; }}
addLayersControls {{ relativeSizes true; layers {{}} expansionRatio 1.0; finalLayerThickness 0.3; minThickness 0.1; nGrow 0; featureAngle 60; nRelaxIter 3; nSmoothSurfaceNormals 1; nSmoothNormals 3; nSmoothThickness 10; maxFaceThicknessRatio 0.5; maxThicknessToMedialRatio 0.3; minMedianAxisAngle 90; nBufferCellsNoExtrude 0; nLayerIter 50; }}
meshQualityControls {{
    #includeEtc "caseDicts/mesh/generation/meshQualityDict"
}}
mergeTolerance 1e-6;
"#,cab("snappyHexMeshDict")))?;
    gravar("system/controlDict",format!("{} application simpleFoam; startFrom startTime; startTime 0; stopAt endTime; endTime 500; deltaT 1; writeControl timeStep; writeInterval 100; purgeWrite 0; writeFormat ascii; writePrecision 8; runTimeModifiable true;\n",cab("controlDict")))?;
    gravar("system/fvSchemes",format!("{} ddtSchemes {{default steadyState;}} gradSchemes {{default Gauss linear;}} divSchemes {{default none; div(phi,U) bounded Gauss upwind; div((nuEff*dev2(T(grad(U))))) Gauss linear;}} laplacianSchemes {{default Gauss linear corrected;}} interpolationSchemes {{default linear;}} snGradSchemes {{default corrected;}}\n",cab("fvSchemes")))?;
    gravar("system/fvSolution",format!("{} solvers {{p {{solver GAMG; smoother GaussSeidel; tolerance 1e-7; relTol 0.1;}} U {{solver smoothSolver; smoother symGaussSeidel; tolerance 1e-8; relTol 0.1;}}}} SIMPLE {{nNonOrthogonalCorrectors 1;}} relaxationFactors {{fields {{p 0.3;}} equations {{U 0.7;}}}}\n",cab("fvSolution")))?;
    gravar("constant/transportProperties",format!("{} transportModel Newtonian; nu [0 2 -1 0 0 0 0] {};\n",cab("transportProperties"),c.viscosidade_cinematica_m2_s))?;
    gravar("constant/turbulenceProperties",format!("{} simulationType laminar;\n",cab("turbulenceProperties")))?;
    gravar("0/U",format!("FoamFile {{version 2.0; format ascii; class volVectorField; object U;}} dimensions [0 1 -1 0 0 0 0]; internalField uniform ({0} 0 0); boundaryField {{entrada {{type fixedValue; value uniform ({0} 0 0);}} saida {{type zeroGradient;}} lados {{type slip;}} objeto {{type noSlip;}}}}\n",c.velocidade_m_s))?;
    gravar("0/p", "FoamFile {version 2.0; format ascii; class volScalarField; object p;} dimensions [0 2 -2 0 0 0 0]; internalField uniform 0; boundaryField {entrada {type zeroGradient;} saida {type fixedValue; value uniform 0;} lados {type zeroGradient;} objeto {type zeroGradient;}}\n".into())?;
    gravar("LEIA.txt","Caso inicial OpenCFD simpleFoam, modelo laminar estacionário. Requer OpenFOAM instalado. Confira malha, patches, condições de contorno e adequação do regime. Execute no diretório do caso: blockMesh; snappyHexMesh -overwrite; checkMesh; simpleFoam. Faça estudo de independência de malha e convergência. A geometria STL está em metros.\n".into())?;
    Ok(())
}
