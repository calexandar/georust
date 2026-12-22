use app::domain::layers as layer_domain;
use app::geospatial::RasterInfo;
use app::models::{Dataset, Layer, Role, User};
use georust_formats::inspect_raster;
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;

mod support;

struct CoverageFixture {
    dataset: Dataset,
    layer: Layer,
    admin: User,
    path: std::path::PathBuf,
}

impl CoverageFixture {
    async fn cleanup(self) {
        let _ = std::fs::remove_file(self.path);
    }
}

async fn setup() -> laravel::Result<CoverageFixture> {
    let unique = laravel::str::uuid7();
    let admin = support::make_user("WCS Admin", &format!("wcs-{unique}@example.com")).await?;
    let organization = support::make_organization("WCS", &format!("wcs-{unique}")).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let (_, dataset, path) = support::make_elevation_dataset(&organization, "Elevation raster").await?;

    let mut layer = layer_domain::create(
        admin.id,
        organization.id,
        &dataset,
        layer_domain::LayerDraft {
            name: "elevation".to_owned(),
            title: "Elevation".to_owned(),
            abstract_text: Some("A small test elevation grid.".to_owned()),
            default_limit: 50,
            max_limit: 500,
            ..Default::default()
        },
    )
    .await?;
    layer_domain::publish(admin.id, &mut layer).await?;

    Ok(CoverageFixture {
        dataset,
        layer,
        admin,
        path,
    })
}

fn gdal_or_skip() -> bool {
    if !support::gdal_tool_available("gdal_translate") || !support::gdal_tool_available("gdalinfo") {
        eprintln!("skipping: GDAL gdal_translate/gdalinfo are not available");
        return false;
    }

    true
}

fn coverage_url(coverage_id: &str, extra: &str) -> String {
    format!("/wcs?SERVICE=WCS&VERSION=2.0.1&REQUEST=GetCoverage&COVERAGEID={coverage_id}&{extra}")
}

fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert!(
        bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]),
        "the body should be a PNG"
    );
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (width, height)
}

fn write_temp_tiff(bytes: &[u8]) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("georust-wcs-{}.tif", laravel::str::uuid7()));
    std::fs::write(&path, bytes).expect("the coverage should be written to a temporary file");
    path
}

fn assert_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "expected {expected}, got {actual}");
}

#[laravel::test]
async fn serves_capabilities_and_describe_coverage(app: Application) -> laravel::Result<()> {
    let mut fixture = setup().await?;
    let coverage_id = fixture.layer.public_id.to_string();

    let capabilities = app.get("/wcs?SERVICE=WCS&VERSION=2.0.1&REQUEST=GetCapabilities").await;
    capabilities
        .assert_ok()
        .assert_header_contains("content-type", "application/xml");
    let xml = capabilities.text();

    assert!(xml.contains("<wcs:Capabilities version=\"2.0.1\""));
    assert!(xml.contains("<ows:Operation name=\"GetCapabilities\">"));
    assert!(xml.contains("<ows:Operation name=\"DescribeCoverage\">"));
    assert!(xml.contains("<ows:Operation name=\"GetCoverage\">"));
    assert!(xml.contains("<ows:Title>Elevation</ows:Title>"));
    assert!(xml.contains("<ows:Abstract>A small test elevation grid.</ows:Abstract>"));
    assert!(xml.contains(&format!("<wcs:CoverageId>{coverage_id}</wcs:CoverageId>")));
    assert!(xml.contains("<ows:LowerCorner>-180 -90</ows:LowerCorner>"));
    assert!(xml.contains("<ows:UpperCorner>180 90</ows:UpperCorner>"));

    let describe = app
        .get(format!(
            "/wcs?SERVICE=WCS&VERSION=2.0.1&REQUEST=DescribeCoverage&COVERAGEID={coverage_id}"
        ))
        .await;
    describe
        .assert_ok()
        .assert_header_contains("content-type", "application/xml");
    let xml = describe.text();

    assert!(xml.contains("<wcs:CoverageDescriptions"));
    assert!(xml.contains(&format!("gml:id=\"coverage-{coverage_id}\"")));
    assert!(xml.contains(
        "<gml:Envelope srsName=\"http://www.opengis.net/def/crs/EPSG/0/4326\" \
         axisLabels=\"Lat Long\" uomLabels=\"deg deg\" srsDimension=\"2\">"
    ));
    assert!(xml.contains("<gml:lowerCorner>-90 -180</gml:lowerCorner>"));
    assert!(xml.contains("<gml:upperCorner>90 180</gml:upperCorner>"));
    assert!(xml.contains("<swe:field name=\"band-1\">"));
    assert!(xml.contains("<swe:description>Byte</swe:description>"));
    assert!(xml.contains("<swe:nilValue reason=\"NoData\">255</swe:nilValue>"));
    assert!(xml.contains("<gml:high>3 2</gml:high>"));
    assert!(xml.contains("<wcs:NativeFormat>image/tiff</wcs:NativeFormat>"));

    layer_domain::unpublish(fixture.admin.id, &mut fixture.layer).await?;
    let capabilities = app.get("/wcs?SERVICE=WCS&REQUEST=GetCapabilities").await.text();
    assert!(!capabilities.contains(&coverage_id));
    let describe = app
        .get(format!("/wcs?REQUEST=DescribeCoverage&COVERAGEID={coverage_id}"))
        .await;
    describe.assert_client_error();
    assert!(describe.text().contains("exceptionCode=\"InvalidParameterValue\""));

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_geotiff_coverages_with_preserved_crs_and_geotransform(app: Application) -> laravel::Result<()> {
    if !gdal_or_skip() {
        return Ok(());
    }

    let fixture = setup().await?;
    let coverage_id = fixture.layer.public_id.to_string();

    let full = app.get(coverage_url(&coverage_id, "FORMAT=image/tiff")).await;
    full.assert_ok().assert_header_contains("content-type", "image/tiff");

    let path = write_temp_tiff(full.bytes());
    let dataset = inspect_raster(&path).expect("the coverage should be a readable GeoTIFF");
    let _ = std::fs::remove_file(&path);

    assert_eq!(dataset.driver, "GTiff");
    assert_eq!(dataset.width, 4);
    assert_eq!(dataset.height, 3);
    assert_eq!(dataset.epsg, Some(4326));
    assert!(dataset.wkt.is_some());
    assert_eq!(dataset.bands.len(), 1);
    assert_eq!(dataset.bands[0].data_type, "Byte");
    assert_eq!(dataset.bands[0].nodata, Some(255.0));
    let transform = dataset
        .geo_transform
        .expect("the coverage should keep its geotransform");
    for (actual, expected) in transform.into_iter().zip([-180.0, 90.0, 0.0, 90.0, 0.0, -60.0]) {
        assert_close(actual, expected);
    }
    let extent = dataset.extent.expect("the coverage should keep its extent");
    for (actual, expected) in extent.into_iter().zip([-180.0, -90.0, 180.0, 90.0]) {
        assert_close(actual, expected);
    }

    let windowed = app
        .get(coverage_url(
            &coverage_id,
            "FORMAT=image/tiff&SUBSET=Long,EPSG:4326(-90,90)&SUBSET=Lat,EPSG:4326(-30,30)\
             &SCALESIZE=Long(4)&SCALESIZE=Lat(2)&INTERPOLATION=nearest&RANGESUBSET=band-1",
        ))
        .await;
    windowed
        .assert_ok()
        .assert_header_contains("content-type", "image/tiff");

    let path = write_temp_tiff(windowed.bytes());
    let dataset = inspect_raster(&path).expect("the windowed coverage should be a readable GeoTIFF");
    let _ = std::fs::remove_file(&path);

    assert_eq!(dataset.width, 4);
    assert_eq!(dataset.height, 2);
    assert_eq!(dataset.epsg, Some(4326));
    assert_eq!(dataset.bands.len(), 1);
    let transform = dataset.geo_transform.expect("the window should have a geotransform");
    for (actual, expected) in transform.into_iter().zip([-90.0, 45.0, 0.0, 30.0, 0.0, -30.0]) {
        assert_close(actual, expected);
    }
    let extent = dataset.extent.expect("the window should have an extent");
    for (actual, expected) in extent.into_iter().zip([-90.0, -30.0, 90.0, 30.0]) {
        assert_close(actual, expected);
    }

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_png_coverages_with_color_maps_and_ranges(app: Application) -> laravel::Result<()> {
    if !gdal_or_skip() {
        return Ok(());
    }

    let fixture = setup().await?;
    let coverage_id = fixture.layer.public_id.to_string();

    let default = app.get(coverage_url(&coverage_id, "FORMAT=image/png")).await;
    default.assert_ok().assert_header_contains("content-type", "image/png");
    assert_eq!(png_size(default.bytes()), (4, 3));

    let grayscale = app
        .get(coverage_url(
            &coverage_id,
            "FORMAT=image/png&COLORMAP=grayscale&COLORRANGE=0,100",
        ))
        .await;
    grayscale.assert_ok();
    let viridis = app
        .get(coverage_url(
            &coverage_id,
            "FORMAT=image/png&COLORMAP=viridis&COLORRANGE=0,100",
        ))
        .await;
    viridis.assert_ok();
    let terrain = app
        .get(coverage_url(
            &coverage_id,
            "FORMAT=image/png&COLORMAP=terrain&COLORRANGE=0,100",
        ))
        .await;
    terrain.assert_ok();
    assert_eq!(png_size(grayscale.bytes()), (4, 3));
    assert_eq!(png_size(viridis.bytes()), (4, 3));
    assert_eq!(png_size(terrain.bytes()), (4, 3));
    assert_ne!(grayscale.bytes(), viridis.bytes());
    assert_ne!(viridis.bytes(), terrain.bytes());
    assert_ne!(grayscale.bytes(), terrain.bytes());

    let scaled = app
        .get(coverage_url(
            &coverage_id,
            "FORMAT=image/png&SUBSET=x(-90,90)&SUBSET=y(-30,30)&SCALESIZE=x(4),y(2)&INTERPOLATION=bilinear",
        ))
        .await;
    scaled.assert_ok().assert_header_contains("content-type", "image/png");
    assert_eq!(png_size(scaled.bytes()), (4, 2));

    let invalid_cases = [
        (
            coverage_url(&coverage_id, "FORMAT=image/png&COLORMAP=inferno"),
            "COLORMAP",
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/png&COLORRANGE=10,5"),
            "COLORRANGE",
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/png&INTERPOLATION=spline"),
            "INTERPOLATION",
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/png&RANGESUBSET=band-1,band-2"),
            "RANGESUBSET",
        ),
    ];

    for (url, locator) in invalid_cases {
        let response = app.get(url.clone()).await;
        response
            .assert_client_error()
            .assert_header_contains("content-type", "application/xml");
        let xml = response.text();
        assert!(
            xml.contains("exceptionCode=\"InvalidParameterValue\"") && xml.contains(&format!("locator=\"{locator}\"")),
            "expected an InvalidParameterValue for {locator} from {url}, got:\n{xml}"
        );
    }

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn reports_ows_exception_reports(app: Application) -> laravel::Result<()> {
    let fixture = setup().await?;
    let coverage_id = fixture.layer.public_id.to_string();
    let missing_id = "00000000-0000-0000-0000-000000000000";

    let cases = vec![
        ("/wcs".to_owned(), "MissingParameterValue", Some("REQUEST")),
        (
            "/wcs?SERVICE=WCS&REQUEST=GetCapabilities&VERSION=1.0.0".to_owned(),
            "InvalidParameterValue",
            Some("VERSION"),
        ),
        (
            "/wcs?SERVICE=WMS&REQUEST=GetCapabilities".to_owned(),
            "InvalidParameterValue",
            Some("SERVICE"),
        ),
        (
            "/wcs?REQUEST=GetLegendGraphic".to_owned(),
            "OperationNotSupported",
            Some("REQUEST"),
        ),
        (
            "/wcs?REQUEST=DescribeCoverage".to_owned(),
            "MissingParameterValue",
            Some("COVERAGEID"),
        ),
        (
            "/wcs?REQUEST=DescribeCoverage&COVERAGEID=not-a-uuid".to_owned(),
            "InvalidParameterValue",
            Some("COVERAGEID"),
        ),
        (
            "/wcs?REQUEST=GetCoverage&FORMAT=image/tiff".to_owned(),
            "MissingParameterValue",
            Some("COVERAGEID"),
        ),
        (coverage_url(&coverage_id, ""), "MissingParameterValue", Some("FORMAT")),
        (
            coverage_url(&coverage_id, "FORMAT=image/jpeg"),
            "InvalidParameterValue",
            Some("FORMAT"),
        ),
        (
            coverage_url(missing_id, "FORMAT=image/tiff"),
            "InvalidParameterValue",
            Some("COVERAGEID"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&SUBSET=x(200,300)"),
            "InvalidParameterValue",
            Some("SUBSET"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&SUBSET=x,EPSG:3857(-90,90)"),
            "InvalidParameterValue",
            Some("SUBSET"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&SUBSET=x(-90,90"),
            "InvalidParameterValue",
            Some("SUBSET"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&SCALESIZE=y(2048)"),
            "InvalidParameterValue",
            Some("SCALESIZE"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&RANGESUBSET=band-0"),
            "InvalidParameterValue",
            Some("RANGESUBSET"),
        ),
        (
            coverage_url(&coverage_id, "FORMAT=image/tiff&COLORMAP=viridis"),
            "InvalidParameterValue",
            Some("COLORMAP"),
        ),
    ];

    for (url, code, locator) in cases {
        let response = app.get(&url).await;
        assert!(
            response.status().is_client_error(),
            "expected a client error from {url}, got {}",
            response.status()
        );
        response.assert_header_contains("content-type", "application/xml");
        let xml = response.text();
        assert!(xml.contains("<ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/2.0\""));
        assert!(
            xml.contains(&format!("exceptionCode=\"{code}\"")),
            "expected {code} from {url}, got:\n{xml}"
        );

        if let Some(locator) = locator {
            assert!(
                xml.contains(&format!("locator=\"{locator}\"")),
                "expected locator {locator} from {url}, got:\n{xml}"
            );
        }
    }

    // A missing source file is a server-side failure and maps to 500.
    std::fs::remove_file(&fixture.path).expect("the fixture file should be removable");
    let response = app.get(coverage_url(&coverage_id, "FORMAT=image/tiff")).await;
    response
        .assert_server_error()
        .assert_header_contains("content-type", "application/xml");
    assert!(response.text().contains("exceptionCode=\"NoApplicableCode\""));

    Ok(())
}

#[laravel::test]
async fn rejects_rotated_raster_metadata_without_publishing_it(app: Application) -> laravel::Result<()> {
    let fixture = setup().await?;

    let mut dataset = Dataset::find(fixture.dataset.id)
        .await?
        .expect("the fixture dataset should exist");
    let raster = dataset
        .raster
        .take()
        .map(|raster| raster.0)
        .expect("the fixture should have raster metadata");
    let rotated = RasterInfo {
        geo_transform: Some([-180.0, 90.0, 1.0, 90.0, 0.0, -60.0]),
        ..raster
    };
    update!(dataset {
        raster: Some(db::Json(rotated))
    })
    .await?;

    let coverage_id = fixture.layer.public_id.to_string();
    let capabilities = app.get("/wcs?REQUEST=GetCapabilities").await.text();
    assert!(!capabilities.contains(&coverage_id));

    let describe = app
        .get(format!("/wcs?REQUEST=DescribeCoverage&COVERAGEID={coverage_id}"))
        .await;
    describe.assert_client_error();
    assert!(describe.text().contains("exceptionCode=\"InvalidParameterValue\""));

    fixture.cleanup().await;

    Ok(())
}
